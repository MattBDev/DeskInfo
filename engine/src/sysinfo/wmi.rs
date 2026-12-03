//! # WMI: asking Windows about hardware with SQL-like queries
//!
//! WMI (Windows Management Instrumentation) is a database Windows keeps about the computer.
//! You ask it with WQL, a small version of SQL: `SELECT SerialNumber FROM Win32_BIOS`. Each
//! "table" is a class (like `Win32_BIOS`), each row an object, each column a property.
//!
//! Talking to WMI goes through COM (Windows' component system):
//! 1. [`connect`] makes a "locator" object and asks it for a connection to a namespace (a group
//!    of classes; the usual one is `ROOT\CIMV2`).
//! 2. [`Wmi::query`] runs a query and reads each row.
//!
//! Values come back as `VARIANT`s: C's way of saying "a value of any type", with a tag field
//! that says which type is inside. [`push_variant`] turns them into text. Think of it as a Java
//! `Object` that you'd check with `instanceof` before casting.

use crate::win::{self, to_hstring};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Ole::{SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound};
use windows::Win32::System::Variant::{
    VAR_CHANGE_FLAGS, VARENUM, VARIANT, VT_ARRAY, VT_BSTR, VT_EMPTY, VT_NULL, VT_VARIANT,
    VariantChangeType, VariantClear,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemServices, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_NONSYSTEM_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator,
};
use windows_core::{BSTR, PCWSTR};

/// The namespace used when none is given.
const DEFAULT_NAMESPACE: &str = r"ROOT\CIMV2";
/// How long to wait for each row.
const ROW_TIMEOUT_MS: i32 = 5000;
/// A query that's still running after this long is cut short.
const QUERY_TIME_LIMIT: Duration = Duration::from_secs(10);
/// Security settings for the connection: Windows' standard login check ("NTLM")...
const RPC_C_AUTHN_WINNT: u32 = 10;
/// ...and no extra permission check on top.
const RPC_C_AUTHZ_NONE: u32 = 0;

/// A lazily opened WMI connection.
pub struct Wmi {
    /// The connection to the default namespace.
    /// `None` = not tried yet; `Some(None)` = tried and failed (don't try again);
    /// `Some(Some(..))` = connected.
    default: Option<Option<IWbemServices>>,
}

impl Wmi {
    pub fn new() -> Self {
        Wmi { default: None }
    }

    /// `{wmi:Class.Property}`: that property of every object of the class, one per line.
    pub fn property(&mut self, class_dot_property: &str) -> String {
        match class_dot_property.rsplit_once('.') {
            // Only letters, digits and `_`, so the text can't change the meaning of the query.
            Some((class, property)) if is_identifier(class) && is_identifier(property) => self
                .query(
                    "",
                    &format!("SELECT {property} FROM {class}"),
                    Some(property),
                ),
            _ => String::new(),
        }
    }

    /// `{wmiq:SELECT ...}` or `{wmiq:ROOT\Other|SELECT ...}`: a full query, optionally in
    /// another namespace.
    pub fn custom_query(&mut self, argument: &str) -> String {
        let (namespace, query) = match argument.split_once('|') {
            Some((namespace, query)) if !namespace.to_ascii_uppercase().starts_with("SELECT") => {
                (namespace.trim(), query.trim())
            }
            _ => ("", argument.trim()),
        };
        self.query(namespace, query, None)
    }

    /// The connection for `namespace` ("" = the default). Only the default one is kept for
    /// reuse; others are rare and opened each time.
    fn services(&mut self, namespace: &str) -> Option<IWbemServices> {
        if !namespace.is_empty() {
            return connect(namespace);
        }
        // `get_or_insert_with` runs `connect` only the first time, like a lazy getter in Java.
        // `clone` on a COM object just adds a reference to the same object.
        self.default
            .get_or_insert_with(|| connect(DEFAULT_NAMESPACE))
            .clone()
    }

    /// Runs a query and returns one line per row.
    /// With `property`, each line is that property's value. Without it, each line has every
    /// property of the row: just the value if there is one, or `Name=Value  Name=Value`.
    fn query(&mut self, namespace: &str, query: &str, property: Option<&str>) -> String {
        let Some(services) = self.services(namespace) else {
            return String::new();
        };
        // SAFETY: COM calls on a valid connection; BSTR is COM's string type and frees itself.
        let rows = unsafe {
            services.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
        };
        let Ok(rows) = rows else {
            win::log(&format!("WMI query failed: {query}"));
            return String::new();
        };

        let mut lines = Vec::new();
        let deadline = Instant::now() + QUERY_TIME_LIMIT;
        loop {
            // `Next` fills in an array of rows; we ask for one at a time.
            let mut row = [None];
            let mut returned = 0u32;
            // SAFETY: both out parameters live until the call returns.
            let result = unsafe { rows.Next(ROW_TIMEOUT_MS, &mut row, &mut returned) };
            if result.is_err() || returned == 0 || Instant::now() > deadline {
                break;
            }
            let Some(object) = row[0].take() else { break };
            match property {
                Some(property) => read_property(&object, property, &mut lines),
                None => {
                    if let Some(line) = read_all_properties(&object) {
                        lines.push(line);
                    }
                }
            }
        }
        lines.retain(|s| !s.trim().is_empty());
        lines.join("\n")
    }
}

/// True for names made only of letters, digits and `_`.
fn is_identifier(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Opens a connection to one WMI namespace.
fn connect(namespace: &str) -> Option<IWbemServices> {
    // SAFETY: COM was started in `main`. Every call either returns an object or an error.
    unsafe {
        let locator: IWbemClassLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let empty = BSTR::new();
        let services = locator
            .ConnectServer(
                &BSTR::from(namespace),
                &empty,
                &empty,
                &empty,
                0,
                &empty,
                None,
            )
            .map_err(|e| win::log(&format!("WMI connect {namespace}: {e}")))
            .ok()?;
        // Tell COM which security to use when talking to WMI; without this some queries fail.
        let _ = CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        );
        Some(services)
    }
}

/// The locator's type, named so the line above stays readable.
type IWbemClassLocator = windows::Win32::System::Wmi::IWbemLocator;

/// Adds the value(s) of one property of `object` to `lines`.
fn read_property(object: &IWbemClassObject, property: &str, lines: &mut Vec<String>) {
    let mut value = VARIANT::default();
    // SAFETY: `Get` fills in `value` (an out parameter). `VariantClear` then frees whatever the
    // VARIANT holds, because COM allocated it, not Rust.
    unsafe {
        if object
            .Get(&to_hstring(property), 0, &mut value, None, None)
            .is_ok()
        {
            push_variant(&value, lines);
        }
        let _ = VariantClear(&mut value);
    }
}

/// Every non-system property of `object` on one line, or `None` if they're all empty.
fn read_all_properties(object: &IWbemClassObject) -> Option<String> {
    let mut cells: Vec<(String, String)> = Vec::new();
    // SAFETY: the usual COM "enumerate" pattern: Begin, Next until it runs out, End. Each `Next`
    // fills in `name` and `value`; `value` is freed with `VariantClear` every time round.
    unsafe {
        if object.BeginEnumeration(WBEM_FLAG_NONSYSTEM_ONLY.0).is_ok() {
            loop {
                let mut name = BSTR::new();
                let mut value = VARIANT::default();
                let (mut cim_type, mut flavor) = (0i32, 0i32);
                if object
                    .Next(0, &mut name, &mut value, &mut cim_type, &mut flavor)
                    .is_err()
                    || name.is_empty()
                {
                    break;
                }
                let mut values = Vec::new();
                push_variant(&value, &mut values);
                let _ = VariantClear(&mut value);
                if !values.is_empty() {
                    cells.push((name.to_string(), values.join(", ")));
                }
            }
            let _ = object.EndEnumeration();
        }
    }
    match cells.len() {
        0 => None,
        1 => Some(cells.remove(0).1),
        _ => Some(
            cells
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("  "),
        ),
    }
}

/// Adds the text of a VARIANT to `out`. A single value adds one item; an array adds one per
/// element.
///
/// # Safety
/// `variant` must be a properly filled-in VARIANT (as returned by WMI). The function is `unsafe`
/// because it reads the union field that the tag says is in use; with a wrong tag it would read
/// garbage.
unsafe fn push_variant(variant: &VARIANT, out: &mut Vec<String>) {
    // A VARIANT is a C *union*: several fields sharing the same memory, plus a tag (`vt`, the
    // "variant type") saying which one is valid. The `Anonymous.Anonymous...` chain is how the
    // generated Rust code spells the nested unions of the C header.
    unsafe {
        let tag = variant.Anonymous.Anonymous.vt;
        if tag == VT_EMPTY || tag == VT_NULL {
            return;
        }

        // An array: the VT_ARRAY bit is set, and the other bits give the element type.
        if tag.0 & VT_ARRAY.0 != 0 {
            let array = variant.Anonymous.Anonymous.Anonymous.parray;
            let element_type = VARENUM(tag.0 & !VT_ARRAY.0);
            let (Ok(first), Ok(last)) =
                (SafeArrayGetLBound(array, 1), SafeArrayGetUBound(array, 1))
            else {
                return;
            };
            for i in first..=last {
                let mut item = VARIANT::default();
                let inner = &mut item.Anonymous.Anonymous;
                // Copy element `i` into `item`, then handle it like a single value.
                let copied = if element_type == VT_BSTR {
                    let mut text = BSTR::new();
                    if SafeArrayGetElement(array, &i, &mut text as *mut _ as *mut _).is_ok() {
                        out.push(text.to_string());
                    }
                    false
                } else if element_type == VT_VARIANT {
                    SafeArrayGetElement(array, &i, &mut item as *mut _ as *mut _).is_ok()
                } else {
                    inner.vt = element_type;
                    SafeArrayGetElement(array, &i, &mut inner.Anonymous as *mut _ as *mut _).is_ok()
                };
                if copied {
                    push_variant(&item, out);
                }
                let _ = VariantClear(&mut item);
            }
            return;
        }

        // A single value: ask COM to convert it to text (a BSTR) for us.
        let mut as_text = VARIANT::default();
        if VariantChangeType(&mut as_text, variant, VAR_CHANGE_FLAGS(0), VT_BSTR).is_ok() {
            let text = (*as_text.Anonymous.Anonymous.Anonymous.bstrVal).to_string();
            out.push(text.trim().to_string());
        }
        let _ = VariantClear(&mut as_text);
    }
}

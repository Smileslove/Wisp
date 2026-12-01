// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(unix)]
mod external;
#[cfg(unix)]
mod gofmt;
#[cfg(unix)]
mod rustfmt;
mod winc_json;

#[cfg(unix)]
pub(crate) use gofmt::GofmtFormatter;
#[cfg(unix)]
pub(crate) use rustfmt::RustfmtFormatter;
pub(crate) use winc_json::WincJsonFormatter;

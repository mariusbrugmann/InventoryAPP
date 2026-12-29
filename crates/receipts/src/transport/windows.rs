use inv_core::ApiResult;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Graphics::Printing::{
    ClosePrinter, EndDocPrinter, EndPagePrinter, EnumPrintersW, OpenPrinterW, StartDocPrinterW, StartPagePrinter,
    WritePrinter, DOC_INFO_1W, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_HANDLE, PRINTER_INFO_4W,
};

use super::printer_error;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Closes the printer on every path out.
struct Printer(PRINTER_HANDLE);

impl Drop for Printer {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful OpenPrinterW and is closed only here.
        let _ = unsafe { ClosePrinter(self.0) };
    }
}

pub fn send(name: &str, data: &[u8]) -> ApiResult<()> {
    let failed = |cause: windows::core::Error| {
        printer_error(format!(
            "Could not print to \"{name}\". Check that the printer is switched on and still installed. ({})",
            cause.message()
        ))
    };
    let wide_name = wide(name);
    let mut handle = PRINTER_HANDLE::default();
    // SAFETY: the name is NUL-terminated and `handle` outlives the call.
    unsafe { OpenPrinterW(PCWSTR(wide_name.as_ptr()), &mut handle, None) }.map_err(failed)?;
    let printer = Printer(handle);

    let mut title = wide("Receipt");
    let mut datatype = wide("RAW");
    let doc = DOC_INFO_1W {
        pDocName: PWSTR(title.as_mut_ptr()),
        pOutputFile: PWSTR::null(),
        pDatatype: PWSTR(datatype.as_mut_ptr()),
    };
    // SAFETY: `doc` and the strings it points to live until the call returns.
    if unsafe { StartDocPrinterW(printer.0, 1, &doc) } == 0 {
        return Err(failed(windows::core::Error::from_thread()));
    }
    let written = write_page(&printer, data).map_err(failed);
    // SAFETY: a document was started on this handle.
    let ended = unsafe { EndDocPrinter(printer.0) }.ok().map_err(failed);
    written.and(ended)
}

fn write_page(printer: &Printer, mut data: &[u8]) -> windows::core::Result<()> {
    // SAFETY: a document is open on this handle.
    unsafe { StartPagePrinter(printer.0) }.ok()?;
    while !data.is_empty() {
        let chunk = data.len().min(64 * 1024);
        let mut sent = 0u32;
        // SAFETY: `data` holds at least `chunk` readable bytes and `sent` outlives the call.
        unsafe { WritePrinter(printer.0, data.as_ptr().cast(), chunk as u32, &mut sent) }.ok()?;
        if sent == 0 {
            return Err(windows::core::Error::from_thread());
        }
        data = &data[(sent as usize).min(data.len())..];
    }
    // SAFETY: a page was started on this handle.
    unsafe { EndPagePrinter(printer.0) }.ok()
}

pub fn printers() -> ApiResult<Vec<String>> {
    const FLAGS: u32 = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let failed = |e: windows::core::Error| printer_error(format!("Could not list the printers. ({})", e.message()));
    let (mut needed, mut count) = (0u32, 0u32);
    // SAFETY: a size query; it fails by design and reports the size in `needed`.
    let sized = unsafe { EnumPrintersW(FLAGS, PCWSTR::null(), 4, None, &mut needed, &mut count) };
    if needed == 0 {
        return sized.map(|()| Vec::new()).map_err(failed);
    }
    // u64 elements keep the buffer aligned for the structs written into it.
    let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
    // SAFETY: the slice covers exactly the allocation, which is at least `needed` bytes.
    let bytes = unsafe { std::slice::from_raw_parts_mut(buffer.as_mut_ptr().cast::<u8>(), needed as usize) };
    // SAFETY: every out pointer is valid for the duration of the call.
    unsafe { EnumPrintersW(FLAGS, PCWSTR::null(), 4, Some(bytes), &mut needed, &mut count) }.map_err(failed)?;
    // SAFETY: on success the buffer starts with `count` PRINTER_INFO_4W values.
    let infos = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<PRINTER_INFO_4W>(), count as usize) };
    Ok(infos
        .iter()
        .filter(|i| !i.pPrinterName.is_null())
        // SAFETY: the name is a NUL-terminated string inside `buffer`, still alive here.
        .filter_map(|i| unsafe { i.pPrinterName.to_string() }.ok())
        .collect())
}

use windows::Win32::Foundation::{GlobalFree, HANDLE};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows::core::{PCWSTR, w};

pub(super) fn evaluate(query: &str) -> Option<String> {
    let query = query.trim();
    let explicit = query.starts_with('=');
    let input = query.strip_prefix('=').unwrap_or(query).as_bytes();
    if input.is_empty() || input.len() > 256 {
        return None;
    }
    let mut parser = Parser {
        input,
        position: 0,
        used_operator: false,
    };
    let value = parser.expression()?;
    if parser.peek().is_some() || !value.is_finite() || !(explicit || parser.used_operator) {
        return None;
    }
    let value = if value == 0.0 { 0.0 } else { value };
    // Keep familiar decimal results readable while retaining precision for scientific values.
    let formatted = if value != 0.0 && !(1e-8..1e15).contains(&value.abs()) {
        format!("{value:.12e}")
    } else {
        let decimal_places = (13.0 - value.abs().log10().floor()).clamp(0.0, 21.0) as usize;
        format!("{value:.decimal_places$}")
    };
    let (mantissa, exponent) = formatted.split_once('e').unwrap_or((&formatted, ""));
    let mantissa = if mantissa.contains('.') {
        mantissa.trim_end_matches('0').trim_end_matches('.')
    } else {
        mantissa
    };
    Some(if exponent.is_empty() {
        mantissa.into()
    } else {
        format!("{mantissa}e{exponent}")
    })
}

struct Parser<'a> {
    input: &'a [u8],
    position: usize,
    used_operator: bool,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<u8> {
        while self
            .input
            .get(self.position)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.position += 1;
        }
        self.input.get(self.position).copied()
    }

    fn take(&mut self, token: u8) -> bool {
        if self.peek() == Some(token) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn expression(&mut self) -> Option<f64> {
        let mut result = self.term()?;
        while let Some(op @ (b'+' | b'-')) = self.peek() {
            self.position += 1;
            self.used_operator = true;
            let right = self.term()?;
            result = if op == b'+' {
                result + right
            } else {
                result - right
            };
            if !result.is_finite() {
                return None;
            }
        }
        Some(result)
    }

    fn term(&mut self) -> Option<f64> {
        let mut result = self.signed()?;
        while let Some(op @ (b'*' | b'/' | b'%')) = self.peek() {
            self.position += 1;
            self.used_operator = true;
            let right = self.signed()?;
            result = match op {
                b'*' => result * right,
                b'/' => result / right,
                _ => result % right,
            };
            if !result.is_finite() {
                return None;
            }
        }
        Some(result)
    }

    fn signed(&mut self) -> Option<f64> {
        if self.take(b'-') {
            return self.signed().map(|value| -value);
        }
        if self.take(b'+') {
            return self.signed();
        }

        let base = self.atom()?;
        if self.take(b'^') {
            self.used_operator = true;
            let value = base.powf(self.signed()?);
            value.is_finite().then_some(value)
        } else {
            Some(base)
        }
    }

    fn atom(&mut self) -> Option<f64> {
        if self.take(b'(') {
            let value = self.expression()?;
            return self.take(b')').then_some(value);
        }

        let start = self.position;
        self.consume_digits();
        if self.input.get(self.position) == Some(&b'.') {
            self.position += 1;
            self.consume_digits();
        }
        if matches!(self.input.get(self.position), Some(b'e' | b'E')) {
            self.position += 1;
            if matches!(self.input.get(self.position), Some(b'+' | b'-')) {
                self.position += 1;
            }
            self.consume_digits();
        }
        let value: f64 = std::str::from_utf8(&self.input[start..self.position])
            .ok()?
            .parse()
            .ok()?;
        value.is_finite().then_some(value)
    }

    fn consume_digits(&mut self) {
        while self
            .input
            .get(self.position)
            .is_some_and(u8::is_ascii_digit)
        {
            self.position += 1;
        }
    }
}

pub(super) fn copy(value: &str) -> Result<(), String> {
    unsafe { copy_unicode(value) }.map_err(|err| format!("Couldn't copy the result: {err}"))
}

unsafe fn copy_unicode(value: &str) -> windows::core::Result<()> {
    // The clipboard requires a non-null owner when replacing data.
    let owner = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }?;
    let written = (|| {
        let text: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let shared =
            unsafe { GlobalAlloc(GMEM_MOVEABLE, text.len() * std::mem::size_of::<u16>()) }?;
        let result = (|| {
            let buffer = unsafe { GlobalLock(shared) };
            if buffer.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            unsafe {
                std::ptr::copy_nonoverlapping(text.as_ptr(), buffer.cast(), text.len());
                let _ = GlobalUnlock(shared);
                OpenClipboard(Some(owner))?;
            }
            let result = unsafe {
                EmptyClipboard().and_then(|()| SetClipboardData(13, Some(HANDLE(shared.0))))
            };
            let _ = unsafe { CloseClipboard() };
            result.map(|_| ())
        })();
        if result.is_err() {
            let _ = unsafe { GlobalFree(Some(shared)) };
        }
        result
    })();
    let _ = unsafe { DestroyWindow(owner) };
    written
}

#[cfg(test)]
mod tests {
    use super::evaluate;

    #[test]
    fn evaluates_arithmetic_without_interpreting_filenames_as_expressions() {
        assert_eq!(evaluate("2 + 3 * 4").as_deref(), Some("14"));
        assert_eq!(evaluate("2 ^ 3 ^ 2").as_deref(), Some("512"));
        assert_eq!(evaluate("(2 + 3) * 4").as_deref(), Some("20"));
        assert_eq!(evaluate("= 0.1 + 0.2").as_deref(), Some("0.3"));
        assert_eq!(evaluate("= 1.25").as_deref(), Some("1.25"));
        assert_eq!(evaluate("1.25"), None);
        assert_eq!(evaluate("1.25.txt"), None);
        assert_eq!(evaluate("12 / 0"), None);
        assert_eq!(evaluate("2+"), None);
        assert_eq!(evaluate("2 + cmd.exe"), None);
    }
}

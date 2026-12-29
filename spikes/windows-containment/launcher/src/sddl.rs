//! The security descriptor of the pipe, as SDDL.

/// `FILE_READ_DATA`, `FILE_WRITE_DATA`, `FILE_READ_ATTRIBUTES`, `READ_CONTROL` (the client reads
/// the pipe's owner) and `SYNCHRONIZE`. Deliberately without `FILE_CREATE_PIPE_INSTANCE` (the
/// same bit as `FILE_APPEND_DATA`), so a client must not ask for `GENERIC_WRITE`.
pub const CALLER_ACCESS: u32 = 0x0001 | 0x0002 | 0x0080 | 0x0002_0000 | 0x0010_0000;

/// Owner and group `SYSTEM`, a protected DACL: `SYSTEM` full control, the caller
/// [`CALLER_ACCESS`], nobody else.
///
/// `caller_sid` is a SID in its string form, as Windows renders it.
#[must_use]
pub fn pipe_sddl(caller_sid: &str) -> String {
    format!("O:SYG:SYD:P(A;;FA;;;SY)(A;;{CALLER_ACCESS:#x};;;{caller_sid})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caller_cannot_create_instances_or_change_security() {
        // Create-instance, delete, write DAC, write owner and the four generic rights.
        assert_eq!(CALLER_ACCESS & (0x4 | 0x000d_0000 | 0xf000_0000), 0);
        assert_eq!(
            pipe_sddl("S-1-5-21-1-2-3-1001"),
            "O:SYG:SYD:P(A;;FA;;;SY)(A;;0x120083;;;S-1-5-21-1-2-3-1001)"
        );
    }
}

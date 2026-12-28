//! What of the JVM's crash report the window shows.

/// `hs_err_pid<pid>.log`, as HotSpot writes it.
#[derive(Default, PartialEq, Eq, Debug)]
pub(super) struct Report {
    /// The signal that was fatal, as the process
    /// itself then ends with an abort.
    pub(super) signal: Option<String>,
    pub(super) frame: Option<String>,
    /// The functions of Kotlin and Java that led there, innermost first.
    pub(super) calls: Vec<String>,
}

impl Report {
    pub(super) fn read(text: &str) -> Self {
        let after = |heading: &str| {
            let mut lines = text.lines();
            lines.find(|line| line.starts_with(heading))?;
            Some(lines)
        };
        let signal = text.lines().find_map(|line| {
            // `#  SIGSEGV (0xb) at pc=0x…, pid=…, tid=…`
            let (signal, _) = line.strip_prefix("#  ")?.split_once(" (0x")?;
            Some(signal.to_owned())
        });
        let frame = after("# Problematic frame:").and_then(|mut lines| lines.next());
        let calls = after("Java frames:").into_iter().flatten();
        Self {
            signal,
            frame: frame.map(|line| line.trim_start_matches(['#', ' ']).to_owned()),
            calls: calls
                .take_while(|line| !line.trim().is_empty())
                // `v` is a stub of the JVM's own.
                .filter(|line| !line.starts_with('v'))
                .filter_map(|line| {
                    let call = line.split_whitespace().find(|word| word.contains('('))?;
                    let (name, _) = call.split_once('(')?;
                    Some(name.to_owned())
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::*;

    #[test]
    fn a_report_is_read_for_its_signal_its_native_frame_and_its_calls() {
        let report = indoc! {"
            #
            # A fatal error has been detected by the Java Runtime Environment:
            #
            #  SIGSEGV (0xb) at pc=0x000072dc02f82f08, pid=1440334, tid=1440334
            #
            # JRE version: OpenJDK Runtime Environment (25.0.5.1+2) (build 25.0.5.1+2)
            # Problematic frame:
            # C  [libskiko-linux-x64.so+0x182f08]  sse2::rect_memset32(unsigned int*, int)+0x48
            #

            Native frames: (J=compiled Java code, j=interpreted, Vv=VM code, C=native code)
            C  [libskiko-linux-x64.so+0x182f08]  sse2::rect_memset32(unsigned int*, int)+0x48
            Java frames: (J=compiled Java code, j=interpreted, Vv=VM code)
            j  org.jetbrains.skia.CanvasKt._nClear(JI)V+0
            J 2423 c1 demo.DialKt.Dial(Landroidx/compose/runtime/Composer;I)V (30 bytes) @ 0x0000
            v  ~StubRoutines::call_stub 0x000072dc7a217fa6

            siginfo: si_signo: 11 (SIGSEGV)
        "};
        assert_eq!(
            Report::read(report),
            Report {
                signal: Some("SIGSEGV".to_owned()),
                frame: Some(
                    "C  [libskiko-linux-x64.so+0x182f08]  \
                     sse2::rect_memset32(unsigned int*, int)+0x48"
                        .to_owned()
                ),
                calls: vec![
                    "org.jetbrains.skia.CanvasKt._nClear".to_owned(),
                    "demo.DialKt.Dial".to_owned(),
                ],
            }
        );
    }

    #[test]
    fn a_report_cut_short_is_read_as_far_as_it_goes() {
        assert_eq!(Report::read(""), Report::default());
        let cut = "#  SIGBUS (0x7) at pc=0x0\n# Problematic frame:";
        assert_eq!(
            Report::read(cut),
            Report {
                signal: Some("SIGBUS".to_owned()),
                ..Report::default()
            }
        );
    }
}

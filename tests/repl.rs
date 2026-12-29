//! End-to-end: run the real binary against stub `yt-dlp`/`mpv` scripts on PATH.
use std::{fs, io::Write, os::unix::fs::PermissionsExt, path::PathBuf, process::{Command, Stdio}};

const YTDLP: &str = "#!/bin/sh
for a in \"$@\"; do last=\"$a\"; done
case \"$*\" in
  \"-f bestaudio --no-playlist -o \"*) case \"$last\" in *T2*) : > \"${0%/*}/offline\";; esac; echo audio > \"Stub [${last##*=}].m4a\"; exit 0;;
  \"-g \"*) case \"$last\" in *v=T2*) exit 1;; esac; echo \"http://direct/${last##*=}\"; exit 0;;
  *playlist_title*) case \"$last\" in *MPREb_x*) printf 'Album - Cool\\tCool Artist, Guest - Topic\\n';; *watch?v=S1*) printf 'NA\\tSong Artist\\n';; esac; exit 0;;
esac
case \"$last\" in
  *music.youtube.com/search?q=fail*) echo boom >&2; exit 1;;
  *music.youtube.com/search*sp=EgWKAQIIAW*) printf 'S1\\tSong\\t3:00\\tNA\\tNA\\thttps://music.youtube.com/watch?v=S1\\n';;
  *music.youtube.com/search*sp=EgWKAQIYAW*) printf 'MPREb_x\\tNA\\tNA\\tNA\\tNA\\thttps://music.youtube.com/browse/MPREb_x\\nMPREb_y\\tNA\\tNA\\tNA\\tNA\\thttps://music.youtube.com/browse/MPREb_y\\n';;
  *browse/MPREb_y*) ;;
  *browse/MPREb_x*) [ -e \"${0%/*}/offline\" ] && { echo offline >&2; exit 1; }; printf 'T1\\tTrack 1\\t1:00\\nT2\\tTrack 2\\t2:00\\n';;
  *none*) ;;
  *fail*) echo boom >&2; exit 1;;
  *) printf 'id1\\tTitle One\\t1:00\\tChan\\tUC1\\nid2\\tTitle Two\\t2:00\\tChan\\tNA\\n';;
esac
";
// echoes its args, then the playlist file it was given
const MPV: &str = "#!/bin/sh
echo \"mpv $*\"
for a; do case \"$a\" in --playlist=*) while read -r l; do echo \"$l\"; done < \"${a#--playlist=}\";; esac; done
";

fn run(name: &str, tools: &[(&str, &str)], input: &str) -> (String, String) {
    let dir: PathBuf = std::env::temp_dir().join(format!("earbud-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (n, body) in tools {
        let p = dir.join(n);
        fs::write(&p, body).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_earbud"))
        .env("PATH", &dir)
        .env("EARBUD_STREAM_WAIT", "0")
        .env("EARBUD_SAVED", dir.join("saved.tsv"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let _ = fs::remove_dir_all(&dir);
    (String::from_utf8_lossy(&out.stdout).into(), String::from_utf8_lossy(&out.stderr).into())
}

#[test]
fn full_session() {
    let input = "\n1\nlofi\nlist\n1\nchannel 1\nchannel 2\nchannel 9\nopen http://x/playlist\nnone\nfail\nhelp\n";
    let (out, err) = run("full", &[("yt-dlp", YTDLP), ("mpv", MPV)], input);
    assert!(out.contains("no result 1; search first"));
    assert!(out.contains(" 1. Title One [1:00] — Chan"));
    assert!(out.contains("▶ Title One [1:00]"));
    assert!(out.contains("no channel for result 2; search first"));
    assert!(out.contains("no channel for result 9; search first"));
    assert!(out.contains("no results"));
    assert!(out.contains("list a channel or playlist URL"));
    assert!(out.contains("http://direct/id1"), "plays the pre-resolved stream URL");
    assert!(!out.contains("direct/id2"), "picking from a search plays only that result");
    assert!(err.contains("boom"));
    assert!(!err.contains("missing:"));
}

#[test]
fn music_mode_albums_and_all() {
    let input = "all\nmusic\nbill evans\nlist\n3\n2\n1\nall\nback\nfail\nmusic\nquit\n";
    let (out, err) = run("music", &[("yt-dlp", YTDLP), ("mpv", MPV)], input);
    assert!(out.contains("nothing to play; search first"));
    assert!(out.contains("music mode on"));
    assert!(out.contains("no results"), "an album with no tracks leaves the list alone");
    assert!(out.contains(" 1. Song [3:00] — Song Artist"));
    assert!(out.contains(" 2. [album] Cool — Cool Artist"));
    assert!(out.contains(" 3. [album] MPREb_y"), "unresolved album falls back to its id");
    assert!(out.contains(" 1. Track 1 [1:00]"));
    // picking track 1 of an album queues the rest (T1 then T2); `all` does too. Every entry carries its
    // title; T2's stream URL fails to resolve in the stub, so it falls back to the watch URL.
    let queue = "#EXTINF:-1,Track 1\nhttp://direct/T1\n#EXTINF:-1,Track 2\nhttps://www.youtube.com/watch?v=T2\n";
    assert_eq!(out.matches(queue).count(), 2);
    assert!(out.contains("--input-conf="));
    assert!(out.contains("music mode off"));
    assert!(err.contains("boom"), "a failing songs search reports its error");
    // `back` after opening the album shows the search list again (search, list, back)
    assert_eq!(out.matches(" 1. Song [3:00]").count(), 3);
}

#[test]
fn save_and_replay() {
    // empty list, save a video and an album, duplicate, then view and play from the saved list
    let input = "saved\nsave 1\nlofi\nsave 1\nsave 1\nsave 9\nmusic\nbill evans\nsave 2\nsaved\n1\nunsave 1\nsaved\n1\n1\n";
    let (out, err) = run("saved", &[("yt-dlp", YTDLP), ("mpv", MPV)], input);
    assert!(out.contains("nothing saved"));
    assert!(out.contains("saved: Title One"));
    assert!(out.contains("already saved: Title One"));
    assert!(out.contains("saved: Cool"), "album saved without its prefix");
    assert!(out.contains("no result 9"));
    assert!(out.contains("/audio/Stub [id1].m4a"), "plays the downloaded file, not the stream");
    assert!(out.contains("/audio/Cool/Stub [T1].m4a"), "album tracks go in a folder named after the album");
    assert!(!out.contains("http://direct/id1"));
    assert!(out.contains("downloading Track 2"), "saving an album downloads its tracks");
    // the stub's network "goes down" once the album's last track is downloaded: the album still opens, from its saved track list
    assert!(out.contains(" 1. Track 1 [1:00]"));
    assert!(out.contains("removed"));
    assert!(err.is_empty(), "{err}");
}

#[test]
fn missing_tools_are_reported() {
    let (_, err) = run("none", &[], "lofi\n");
    assert!(err.contains("missing: yt-dlp mpv"));
    assert!(err.contains("can't run yt-dlp"));
}

#[test]
fn missing_mpv_is_reported_on_play() {
    let (_, err) = run("nompv", &[("yt-dlp", YTDLP)], "lofi\n1\nquit\n");
    assert!(err.contains("missing: mpv"));
    assert!(err.contains("can't run mpv"));
}

/// Ctrl-C at the prompt must not quit, and backspace on an empty prompt means `back`.
/// Needs a real tty, so use a pty.
#[test]
fn ctrl_c_keeps_running() {
    use std::{fs::File, io::Read, os::fd::{FromRawFd, OwnedFd}};
    let (mut m, mut s) = (0, 0);
    // a 0x0 pty makes rustyline query the cursor position and wait forever
    assert_eq!(unsafe { libc::openpty(&mut m, &mut s, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) }, 0);
    let ws = libc::winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 };
    assert_eq!(unsafe { libc::ioctl(s, libc::TIOCSWINSZ, &ws) }, 0);
    let (mut master, slave) = unsafe { (File::from_raw_fd(m), OwnedFd::from_raw_fd(s)) };
    let mut child = Command::new(env!("CARGO_BIN_EXE_earbud"))
        .env("PATH", "")
        .stdin(slave.try_clone().unwrap())
        .stdout(slave.try_clone().unwrap())
        .stderr(slave)
        .spawn()
        .unwrap();
    // wait for output after each keystroke instead of sleeping: startup speed varies
    let mut out = String::new();
    let mut from = 0;
    for (send, expect) in [(&b""[..], "earbud> "), (b"\x03", "earbud> "), (b"ab\x7f\x7f\x7f", "nothing to go back to"), (b"", "earbud> "), (b"help\r", "While playing"), (b"", "earbud> "), (b"\x04", "")] {
        master.write_all(send).unwrap();
        let mut buf = [0u8; 4096];
        while !out[from..].contains(expect) {
            let mut pfd = libc::pollfd { fd: m, events: libc::POLLIN, revents: 0 };
            assert!(unsafe { libc::poll(&mut pfd, 1, 15_000) } > 0, "timed out waiting for {expect:?}; output so far: {out:?}");
            match master.read(&mut buf) {
                Ok(n @ 1..) => out.push_str(&String::from_utf8_lossy(&buf[..n])),
                _ => break,
            }
        }
        // consume only up to the match: the next prompt may already be buffered
        from += out[from..].find(expect).unwrap_or(0) + expect.len();
    }
    assert!(child.wait().unwrap().success());
    assert!(out.contains("search YouTube"), "REPL quit on ctrl-c: {out}");
}

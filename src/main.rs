use rustyline::{error::ReadlineError, DefaultEditor};
use std::process::Command;

#[derive(Debug, PartialEq)]
struct Video {
    id: String,
    title: String,
    duration: String,
    channel: String,
    channel_id: String,
}

#[derive(Debug, PartialEq)]
enum Cmd {
    Empty,
    Quit,
    Help,
    List,
    Play(usize),
    Channel(usize),
    Open(String),
    Search(String),
}

const HELP: &str = "<text>  search YouTube\n<number>  play that result (audio only)\nlist     show last results\nchannel <number>  list that result's channel uploads\nopen <url>  list a channel or playlist URL\nhelp     this help\nquit     exit (or ctrl-d)\nWhile playing: space pauses, q stops.";

fn parse_command(line: &str) -> Cmd {
    let line = line.trim();
    match line {
        "" => Cmd::Empty,
        "quit" | "exit" => Cmd::Quit,
        "help" | "?" => Cmd::Help,
        "list" => Cmd::List,
        _ if line.starts_with("channel ") => match line[8..].trim().parse() {
            Ok(n) => Cmd::Channel(n),
            Err(_) => Cmd::Search(line.to_string()),
        },
        _ if line.starts_with("open ") => Cmd::Open(line[5..].trim().to_string()),
        _ => match line.parse::<usize>() {
            Ok(n) => Cmd::Play(n),
            Err(_) => Cmd::Search(line.to_string()),
        },
    }
}

fn parse_videos(out: &str) -> Vec<Video> {
    out.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some(Video {
                id: f.next()?.into(),
                title: f.next()?.into(),
                duration: f.next()?.into(),
                channel: f.next().unwrap_or("").into(),
                channel_id: f.next().filter(|s| *s != "NA").unwrap_or("").into(),
            })
        })
        .collect()
}

fn format_video(i: usize, v: &Video) -> String {
    format!("{:>2}. {} [{}] — {}", i + 1, v.title, v.duration, v.channel)
}

/// 1-based pick from the last results.
fn select(results: &[Video], n: usize) -> Option<&Video> {
    results.get(n.wrapping_sub(1))
}

fn search_args(target: &str) -> Vec<String> {
    vec![
        "--flat-playlist".into(),
        "--print".into(),
        "%(id)s\t%(title)s\t%(duration_string)s\t%(channel)s\t%(channel_id)s".into(),
        "--playlist-end=25".into(),
        target.into(),
    ]
}

fn mpv_args(id: &str) -> Vec<String> {
    vec![
        "--no-video".into(),
        "--ytdl-format=bestaudio".into(),
        "--msg-level=all=no,statusline=status".into(),
        "--term-playing-msg=".into(),
        "--term-status-msg=${time-pos} / ${duration}".into(),
        format!("https://www.youtube.com/watch?v={id}"),
    ]
}

// Process glue below: thin wrappers, exercised by hand rather than unit tests.
fn fetch(target: &str) -> Result<Vec<Video>, String> {
    let out = Command::new("yt-dlp")
        .args(search_args(target))
        .output()
        .map_err(|e| format!("can't run yt-dlp (brew install yt-dlp): {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(parse_videos(&String::from_utf8_lossy(&out.stdout)))
}

fn channel_url(v: &Video) -> Option<String> {
    (!v.channel_id.is_empty()).then(|| format!("https://www.youtube.com/channel/{}/videos", v.channel_id))
}

fn play(v: &Video) {
    println!("▶ {} [{}]", v.title, v.duration);
    if let Err(e) = Command::new("mpv").args(mpv_args(&v.id)).status() {
        eprintln!("can't run mpv (brew install mpv): {e}");
    }
}

fn show(results: &mut Vec<Video>, target: &str) {
    match fetch(target) {
        Ok(r) if r.is_empty() => println!("no results"),
        Ok(r) => {
            *results = r;
            results.iter().enumerate().for_each(|(i, v)| println!("{}", format_video(i, v)));
        }
        Err(e) => eprintln!("{e}"),
    }
}

/// First-run check: names the missing tools so a new user knows what to install.
fn missing_tools() -> Vec<&'static str> {
    ["yt-dlp", "mpv"]
        .into_iter()
        .filter(|t| Command::new(t).arg("--version").output().is_err())
        .collect()
}

fn main() {
    let missing = missing_tools();
    if !missing.is_empty() {
        eprintln!("missing: {0}\ninstall with: brew install {0}   (or your package manager)\n", missing.join(" "));
    }
    let mut rl = DefaultEditor::new().expect("terminal");
    let mut results: Vec<Video> = vec![];
    println!("\x1b[31m(▶)\x1b[0m earbud — type to search, number to play, help for more");
    loop {
        let line = match rl.readline("earbud> ") {
            Ok(l) => l,
            Err(ReadlineError::Interrupted) => continue,
            Err(_) => break,
        };
        let _ = rl.add_history_entry(line.trim());
        match parse_command(&line) {
            Cmd::Empty => {}
            Cmd::Quit => break,
            Cmd::Help => println!("{HELP}"),
            Cmd::List => results.iter().enumerate().for_each(|(i, v)| println!("{}", format_video(i, v))),
            Cmd::Play(n) => match select(&results, n) {
                Some(v) => play(v),
                None => println!("no result {n}; search first"),
            },
            Cmd::Channel(n) => match select(&results, n).and_then(channel_url) {
                Some(u) => show(&mut results, &u),
                None => println!("no channel for result {n}; search first"),
            },
            Cmd::Open(u) => show(&mut results, &u),
            Cmd::Search(q) => show(&mut results, &format!("ytsearch10:{q}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(id: &str) -> Video {
        Video { id: id.into(), title: "T".into(), duration: "1:00".into(), channel: "C".into(), channel_id: "UC1".into() }
    }

    #[test]
    fn commands() {
        assert_eq!(parse_command(""), Cmd::Empty);
        assert_eq!(parse_command("   "), Cmd::Empty);
        assert_eq!(parse_command("quit"), Cmd::Quit);
        assert_eq!(parse_command("exit"), Cmd::Quit);
        assert_eq!(parse_command("help"), Cmd::Help);
        assert_eq!(parse_command("?"), Cmd::Help);
        assert_eq!(parse_command("list"), Cmd::List);
        assert_eq!(parse_command(" 3 "), Cmd::Play(3));
        assert_eq!(parse_command("bill evans"), Cmd::Search("bill evans".into()));
        assert_eq!(parse_command("channel 2"), Cmd::Channel(2));
        assert_eq!(parse_command("channel foo"), Cmd::Search("channel foo".into()));
        assert_eq!(parse_command("open https://y/x"), Cmd::Open("https://y/x".into()));
        assert_eq!(parse_command("-1"), Cmd::Search("-1".into()));
    }

    #[test]
    fn parses_videos() {
        let out = "a\tTitle A\t1:00\tChan A\tNA\nb\tTitle B\t2:00\t\nbad line\n";
        let vs = parse_videos(out);
        assert_eq!(vs.len(), 2);
        assert_eq!(vs[0], Video { id: "a".into(), title: "Title A".into(), duration: "1:00".into(), channel: "Chan A".into(), channel_id: "".into() });
        assert_eq!(vs[1].channel, "");
        // missing channel field entirely still parses
        assert_eq!(parse_videos("c\tT\t3:00")[0].channel, "");
        assert!(parse_videos("").is_empty());
    }

    #[test]
    fn formats_video() {
        assert_eq!(format_video(0, &v("x")), " 1. T [1:00] — C");
        assert_eq!(format_video(9, &v("x")), "10. T [1:00] — C");
    }

    #[test]
    fn builds_channel_url() {
        assert_eq!(channel_url(&v("x")).unwrap(), "https://www.youtube.com/channel/UC1/videos");
        let mut no = v("x");
        no.channel_id.clear();
        assert!(channel_url(&no).is_none());
    }

    #[test]
    fn selects_one_based() {
        let rs = vec![v("a"), v("b")];
        assert_eq!(select(&rs, 1).unwrap().id, "a");
        assert_eq!(select(&rs, 2).unwrap().id, "b");
        assert!(select(&rs, 0).is_none());
        assert!(select(&rs, 3).is_none());
        assert!(select(&[], 1).is_none());
    }

    #[test]
    fn builds_args() {
        let s = search_args("ytsearch10:lofi");
        assert_eq!(s.last().unwrap(), "ytsearch10:lofi");
        assert!(s.contains(&"--flat-playlist".to_string()));
        let m = mpv_args("abc");
        assert_eq!(m.last().unwrap(), "https://www.youtube.com/watch?v=abc");
        assert!(m.contains(&"--no-video".to_string()));
        assert!(m.contains(&"--term-status-msg=${time-pos} / ${duration}".to_string()));
    }

    #[test]
    fn help_mentions_commands() {
        for w in ["list", "quit", "help"] {
            assert!(HELP.contains(w));
        }
    }
}

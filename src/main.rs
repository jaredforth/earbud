use rustyline::{error::ReadlineError, DefaultEditor};
use std::process::Command;

#[derive(Debug, PartialEq)]
struct Video {
    id: String,
    title: String,
    duration: String,
    channel: String,
}

#[derive(Debug, PartialEq)]
enum Cmd {
    Empty,
    Quit,
    Help,
    List,
    Play(usize),
    Search(String),
}

const HELP: &str = "<text>  search YouTube\n<number>  play that result (audio only)\nlist     show last results\nhelp     this help\nquit     exit (or ctrl-d)\nWhile playing: space pauses, q stops.";

fn parse_command(line: &str) -> Cmd {
    let line = line.trim();
    match line {
        "" => Cmd::Empty,
        "quit" | "exit" => Cmd::Quit,
        "help" | "?" => Cmd::Help,
        "list" => Cmd::List,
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

fn search_args(query: &str) -> Vec<String> {
    vec![
        "--flat-playlist".into(),
        "--print".into(),
        "%(id)s\t%(title)s\t%(duration_string)s\t%(channel)s".into(),
        format!("ytsearch10:{query}"),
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
fn search(query: &str) -> Result<Vec<Video>, String> {
    let out = Command::new("yt-dlp")
        .args(search_args(query))
        .output()
        .map_err(|e| format!("can't run yt-dlp (brew install yt-dlp): {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(parse_videos(&String::from_utf8_lossy(&out.stdout)))
}

fn play(v: &Video) {
    println!("▶ {} [{}]", v.title, v.duration);
    if let Err(e) = Command::new("mpv").args(mpv_args(&v.id)).status() {
        eprintln!("can't run mpv (brew install mpv): {e}");
    }
}

fn main() {
    let mut rl = DefaultEditor::new().expect("terminal");
    let mut results: Vec<Video> = vec![];
    println!("earbud — type to search, number to play, help for more");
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
            Cmd::Search(q) => match search(&q) {
                Ok(r) if r.is_empty() => println!("no results"),
                Ok(r) => {
                    results = r;
                    results.iter().enumerate().for_each(|(i, v)| println!("{}", format_video(i, v)));
                }
                Err(e) => eprintln!("{e}"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(id: &str) -> Video {
        Video { id: id.into(), title: "T".into(), duration: "1:00".into(), channel: "C".into() }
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
        assert_eq!(parse_command("-1"), Cmd::Search("-1".into()));
    }

    #[test]
    fn parses_videos() {
        let out = "a\tTitle A\t1:00\tChan A\nb\tTitle B\t2:00\t\nbad line\n";
        let vs = parse_videos(out);
        assert_eq!(vs.len(), 2);
        assert_eq!(vs[0], Video { id: "a".into(), title: "Title A".into(), duration: "1:00".into(), channel: "Chan A".into() });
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
        let s = search_args("lofi");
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

<p align="center"><img src="logo.svg" alt="earbud logo" width="96"></p>

# earbud

[![CI](https://github.com/jaredforth/earbud/actions/workflows/ci.yml/badge.svg)](https://github.com/jaredforth/earbud/actions/workflows/ci.yml)
[![coverage](https://codecov.io/gh/jaredforth/earbud/graph/badge.svg)](https://codecov.io/gh/jaredforth/earbud)

Search and listen to YouTube from the terminal. A small REPL over
[`yt-dlp`](https://github.com/yt-dlp/yt-dlp) (search) and [`mpv`](https://mpv.io) (audio-only playback).

## Install

    brew install yt-dlp mpv
    cargo install --path .

## Use

    $ earbud
    earbud> bill evans beautiful love
     1. Beautiful Love ... [5:09] — Bill Evans
     2. ...
    earbud> 1
    ▶ Beautiful Love ... [5:09]
    00:00:12 / 00:05:09

| Input    | Action                          |
|----------|---------------------------------|
| `<text>` | search YouTube (top 10)         |
| `<n>`    | play result *n*, audio only     |
| `list`   | show the last results           |
| `help`   | show help                       |
| `quit`   | exit (`exit`, ctrl-d also work) |

While playing: `space` pauses, `q` stops and returns to the prompt.
Ctrl-C during playback also exits `earbud`; use `q`.

## Test

    cargo test

Unit tests cover all parsing, formatting, selection and argument-building logic.
The thin wrappers that spawn `yt-dlp`/`mpv` and the REPL loop are tested by hand.

## License

[GPL-3.0-only](LICENSE). Copyleft: derivatives must stay free under the same terms.

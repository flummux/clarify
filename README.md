# clarify

A small session picker and manager for the flummux terminal multiplexer.

```
 clarify

 New Session
 > Ephemeral
   Stored

 Sessions
   1 – notes  1 window
   2 – work   3 windows  (attached)
```

## Install

Requires Rust 1.88 or later, and a `flummux` that has the `session_activity`
format variable on your `PATH` or in `~/.cargo/bin`.

```sh
cargo install --git https://github.com/flummux/clarify
```

Or, from a checkout, `cargo install --path .`

## Usage

Run `clarify`, or set it as your terminal's startup command to choose a session
whenever you open a window.

- **Ephemeral** starts a session that ends as soon as you detach from it.
  Ephemeral sessions are not listed in the picker.
- **Stored** starts a session that keeps running after you detach. Enter a name,
  or leave it blank to have flummux number it. If a stored session with that
  name already exists, you are attached to it.
- Selecting a session under **Sessions** attaches to it.

Sessions are listed most recently used first. To list them by name instead, run
`clarify --sort-by alphabetic`; the default is `--sort-by latest`.

Inside flummux, clarify switches the current client instead of nesting another.

### Keys

| Key | Action |
| --- | --- |
| `j` / `k`, `↓` / `↑` | Move |
| `g` / `G`, `Home` / `End` | Jump to first / last |
| `Enter` | Select |
| `1`–`9`, `0` | Attach immediately to the first ten sessions listed (`0` selects the tenth) |
| `r` | Rename the selected session |
| `d` | Kill the selected session (asks first) |
| `q`, `Esc`, `Ctrl-C` | Quit |

Outside flummux, quitting leaves you in a plain login shell. Inside, it returns
you to the shell you ran it from.

## Licence

clarify is licensed under either of [MIT](LICENSE-MIT) or
[Apache-2.0](LICENSE-APACHE), at your option.

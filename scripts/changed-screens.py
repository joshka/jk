#!/usr/bin/env python3
"""Say which recorded screens a pull request changed, compared with main.

Compares the terminal state saved beside each screenshot, not its pixels. Every recording makes a
new demo repository, so change IDs, folder names and timings differ each time; those are ignored.

The report workflow runs this with write access on files that pull request code produced. Treat
every downloaded name, number and string as untrusted.
"""

import argparse
import base64
from concurrent.futures import ThreadPoolExecutor
import difflib
import html
import io
import json
from pathlib import Path
import re
import subprocess
import zipfile

MARKER = "<!-- jk:changed-screens -->"
PREFIX = "manual-evidence-"
NAME = re.compile(r"[a-z0-9][a-z0-9-]{0,79}")
FILE_LIMIT = 10 * 1024 * 1024
PNG = b"\x89PNG\r\n\x1a\n"
SHOWN_SCREENS = 8
SHOWN_LINES = 14

# jj writes change IDs with the letters k-z and commit IDs in hex. Beside a timestamp, a commit ID
# may be only its short prefix, and the workspace list cuts IDs off at the edge of the screen.
IDENTIFIER = re.compile(
    r"(?<![A-Za-z0-9])(?:[k-z]{8,32}|(?=[a-f]*[0-9])[0-9a-f]{8,128})(?![A-Za-z0-9])"
    r"|(?<=\d\d:\d\d:\d\d )[0-9a-f]{1,8}(?![A-Za-z0-9])"
    r"|(?<= change )[k-z]{1,8}(?= *$)"
)
# Demo repositories have fixed dates, so "11 months ago" becomes "1 year ago" without a change.
DURATION = re.compile(
    r"\b\d+(?:\.\d+)? (?:us|ms|s)\b"
    r"|\b\d+ (?:second|minute|hour|day|week|month|year)s? ago\b"
)
TEMPORARY = re.compile(r"\.([A-Za-z0-9]{6})(?=/|$)")


def gh(*arguments):
    return subprocess.run(["gh", "api", *arguments], capture_output=True, check=True).stdout


def fetch(repository, run, directory):
    """Download the states, screenshots and outcome of every scenario in a workflow run."""
    listing = gh(
        "--paginate", f"repos/{repository}/actions/runs/{int(run)}/artifacts?per_page=100",
        "--jq", ".artifacts[] | {id, name, expired}",
    ).decode()
    newest = {}
    for line in listing.splitlines():
        artifact = json.loads(line)
        name = artifact["name"].removeprefix(PREFIX)
        if artifact["name"].startswith(PREFIX) and NAME.fullmatch(name) and not artifact["expired"]:
            # A rerun uploads the same name again.
            newest[name] = max(newest.get(name, 0), artifact["id"])

    def download(item):
        name, identifier = item
        archive = zipfile.ZipFile(io.BytesIO(
            gh(f"repos/{repository}/actions/artifacts/{identifier}/zip")
        ))
        target = directory / name
        target.mkdir(parents=True, exist_ok=True)
        for entry in archive.infolist():
            path = Path(entry.filename)
            if (path.name == entry.filename and path.suffix in {".json", ".png"}
                    and NAME.fullmatch(path.stem) and entry.file_size <= FILE_LIMIT):
                (target / path.name).write_bytes(archive.read(entry))

    with ThreadPoolExecutor(8) as pool:
        list(pool.map(download, newest.items()))
    return len(newest)


def temporary_names(scenario):
    """Read the random folder suffixes this recording used, such as `aB3xYz` in `squash.aB3xYz`."""
    try:
        repository = json.loads((scenario / "fixture.json").read_text())["repository"]
        return set(TEMPORARY.findall(str(repository)))
    except (OSError, ValueError, KeyError, TypeError):
        return set()


def rows(state):
    """Flatten each terminal row to its text and one style per character."""
    result = []
    for row in state["viewport"]:
        text, styles = "", []
        for span in row if isinstance(row, list) else [row]:
            content, style = (span, None) if isinstance(span, str) else (
                span[0], json.dumps(state["styles"][span[1]], sort_keys=True))
            text += content
            styles += [style] * len(content)
        result.append((text, styles))
    return result


def masked(state, temporary):
    """Return raw text, comparable text and comparable styles for each row."""
    seen = {}
    screen = rows(state)
    whole = "\n".join(text for text, _ in screen)
    hidden = set()
    for name in temporary:
        # A long path wraps anywhere, so allow a line break and indentation between characters.
        pattern = r"(?:[ ▌│█]*\n[ ▌│█]*)?".join(map(re.escape, name))
        for match in re.finditer(pattern, whole):
            hidden.update(i for i in range(*match.span()) if whole[i].isalnum())
    result, offset = [], 0
    for text, styles in screen:
        styles = list(styles)
        characters = list(text)
        for index in range(len(text)):
            if offset + index in hidden:
                characters[index] = "?"
        offset += len(text) + 1
        plain = "".join(characters)

        def identify(match):
            styles[match.start():match.end()] = ["id"] * len(match[0])
            if len(match[0]) < 8:
                return "#"  # How much jj shows depends on the other random IDs.
            label = str(seen.setdefault(match[0][:8], len(seen)))
            return f"#{label}".ljust(len(match[0]), "#")

        plain = DURATION.sub("<time>", IDENTIFIER.sub(identify, plain))
        if len(plain) != len(text) or "<time>" in plain:
            # The rest of the row moved, so its columns and styles no longer line up.
            plain, styles = re.sub(r" +", " ", plain), []
        end = len(plain.rstrip())
        result.append((text.rstrip(), plain.rstrip(), tuple(styles[:end])))
    return result


def difference(base, head):
    """Describe how two masked screens differ, or return None when they match."""
    if [row[1:] for row in base] == [row[1:] for row in head]:
        return None
    old = [re.sub(r"#[0-9]*#*", "#", row[1]) for row in base]
    new = [re.sub(r"#[0-9]*#*", "#", row[1]) for row in head]
    lines = []
    for action, a, b, c, d in difflib.SequenceMatcher(None, old, new, False).get_opcodes():
        if action != "equal":
            lines += [f"- {row[0]}" for row in base[a:b]] + [f"+ {row[0]}" for row in head[c:d]]
    if lines:
        return {"kind": "text", "lines": lines}
    if [row[1] for row in base] != [row[1] for row in head]:
        return {"kind": "order", "lines": []}
    return {"kind": "color", "lines": []}


def load(directory):
    """Index checkpoints by scenario and name, skipping files that are not terminal states."""
    screens, failed = {}, []
    for scenario in sorted(path for path in directory.iterdir() if path.is_dir()):
        try:
            status = json.loads((scenario / "capture-metadata.json").read_text())["status"]
        except (OSError, ValueError, KeyError, TypeError):
            status = "missing"
        if status != "passed":
            failed.append(scenario.name)
            continue
        temporary = temporary_names(scenario)
        for path in sorted(scenario.glob("*.json")):
            image = path.with_suffix(".png")
            if image.exists() and image.read_bytes()[:8] == PNG:
                try:
                    screen = masked(json.loads(path.read_text()), temporary)
                except (ValueError, KeyError, TypeError, IndexError):
                    failed.append(scenario.name)
                    break
                screens[scenario.name, path.stem] = (screen, image)
    return screens, failed


def compare(base_directory, head_directory):
    base, base_failed = load(base_directory)
    head, failed = load(head_directory)
    changes = []
    for key in sorted(base.keys() | head.keys()):
        if key[0] in failed or (key[0] in base_failed and key not in base):
            continue
        if key not in base:
            change = {"kind": "new", "lines": []}
        elif key not in head:
            change = {"kind": "removed", "lines": []}
        else:
            change = difference(base[key][0], head[key][0])
        if change:
            changes.append({
                **change, "scenario": key[0], "screen": key[1],
                "before": base[key][1] if key in base else None,
                "after": head[key][1] if key in head else None,
            })
    return {"changes": changes, "failed": failed, "total": len(head)}


KINDS = {
    "text": "changed", "color": "only colors or styles changed",
    "order": "shows different changes", "new": "new", "removed": "removed",
}


def count(number, noun):
    return f"{number} {noun}{'' if number == 1 else 's'}"


def markdown(result, run_url, page_url=None, baseline_url=None):
    """Write the pull request comment. Screen text goes only inside code blocks."""
    changes, failed = result["changes"], result["failed"]
    if baseline_url is None:
        title = "Nothing to compare with yet"
    elif changes:
        title = f"{count(len(changes), 'screen')} changed"
    else:
        title = "No recorded screens changed"
    if failed:
        title += f", {count(len(failed), 'recording')} failed"
    parts = [MARKER, f"### {title}", ""]
    if baseline_url is None:
        parts += ["There is no finished recording of `main`. The next merge will make one.", ""]
    if failed:
        parts += ["**Failed, so not compared:** " + ", ".join(f"`{name}`" for name in failed), ""]
    if changes and page_url:
        parts += [f"**[See them before and after]({page_url})**", ""]
    for change in changes[:SHOWN_SCREENS]:
        summary = f"<code>{change['screen']}</code>: {KINDS[change['kind']]}"
        if not change["lines"]:
            parts += [f"- {summary}"]
            continue
        shown = [line.replace("~", "-")[:140] for line in change["lines"][:SHOWN_LINES]]
        if len(change["lines"]) > SHOWN_LINES:
            shown.append(f"  … {len(change['lines']) - SHOWN_LINES} more lines")
        parts += ["", f"<details><summary>{summary}</summary>", "", "~~~~diff", *shown, "~~~~",
                  "", "</details>", ""]
    if len(changes) > SHOWN_SCREENS:
        parts += ["", f"…and {len(changes) - SHOWN_SCREENS} more."]
    compared = f" against [main]({baseline_url})" if baseline_url else ""
    parts += ["", f"{count(result['total'], 'screen')} checked{compared} · "
              f"[all recordings]({run_url})"]
    return "\n".join(parts) + "\n"


def page(result):
    """Write one self-contained page with both screenshots of every changed screen."""
    def picture(path, label):
        if path is None:
            return f"<figure><figcaption>{label}</figcaption><p>None</p></figure>"
        data = base64.b64encode(path.read_bytes()).decode()
        return (f"<figure><figcaption>{label}</figcaption>"
                f'<img alt="{label}" src="data:image/png;base64,{data}"></figure>')

    sections = "".join(
        f"<section><h2>{html.escape(change['screen'])}</h2>"
        f"<p>{html.escape(change['scenario'])}: {KINDS[change['kind']]}</p>"
        f"<div>{picture(change['before'], 'Before')}{picture(change['after'], 'After')}</div>"
        "</section>" for change in result["changes"])
    return (
        '<!doctype html><html lang="en"><meta charset="utf-8">'
        '<meta name="viewport" content="width=device-width">'
        "<title>Changed screens</title><style>"
        "body{font:16px system-ui;margin:2rem;background:#0f141f;color:#d5dae3}"
        "section{margin-bottom:3rem}h2{margin-bottom:0}figure{margin:0;flex:1 1 40rem}"
        "div{display:flex;flex-wrap:wrap;gap:1rem}img{width:100%}</style>"
        f"<h1>{count(len(result['changes']), 'changed screen')}</h1>{sections}</html>\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    command = commands.add_parser("fetch", help="download a run's screens")
    command.add_argument("--repository", required=True)
    command.add_argument("--run", type=int, required=True)
    command.add_argument("--directory", type=Path, required=True)
    command = commands.add_parser("compare", help="write result.json and changed-screens.html")
    command.add_argument("--base", type=Path, required=True)
    command.add_argument("--head", type=Path, required=True)
    command.add_argument("--output", type=Path, required=True)
    command = commands.add_parser("comment", help="print the pull request comment")
    command.add_argument("--result", type=Path, required=True)
    command.add_argument("--run-url", required=True)
    command.add_argument("--baseline-url")
    command.add_argument("--page-url")
    arguments = parser.parse_args()
    if arguments.command == "fetch":
        arguments.directory.mkdir(parents=True, exist_ok=True)
        print(fetch(arguments.repository, arguments.run, arguments.directory), "scenarios")
    elif arguments.command == "compare":
        arguments.base.mkdir(parents=True, exist_ok=True)
        result = compare(arguments.base, arguments.head)
        arguments.output.mkdir(parents=True, exist_ok=True)
        (arguments.output / "changed-screens.html").write_text(page(result))
        (arguments.output / "result.json").write_text(json.dumps(result, default=str))
        print(f"{len(result['changes'])} of {result['total']} screens changed")
    else:
        print(markdown(json.loads(arguments.result.read_text()), arguments.run_url,
                       arguments.page_url or None, arguments.baseline_url or None), end="")


if __name__ == "__main__":
    main()

# Grinder

**Let your AI animate game characters.** Grinder is a tiny MCP server: you ask your AI for a move
("make a right jab"), it builds the animation, checks it with numbers instead of screenshots,
and gives you a file for three.js, Godot or Blender.

![A jab and a kick made by an AI with Grinder, on the free Xbot model](docs/media/demo.gif)

- **Cheap:** a whole jab took ~200 tokens of tool traffic. No screenshots needed.
- **Light:** one ~7 MB program. No GPU, no Blender, works offline.
- **Any AI app:** Claude Code, opencode, Codex, Cursor, Gemini CLI — anything that speaks MCP.
- **Any humanoid rig:** Mixamo, Unreal, Blender Rigify, VRM, or your own.

## 1. Install

Download the file for your system from [Releases](../../releases) and unzip it.
Or build it yourself with Rust: `cargo install --git https://github.com/Beelzebub536/Grinder`

## 2. Connect your AI app

Use the full path to the `grinder` program you downloaded.

| App | How | Tested |
|---|---|---|
| Claude Code | `claude mcp add grinder /path/to/grinder` | ✅ |
| opencode | `opencode mcp add grinder -- /path/to/grinder` | ✅ (even with a free model) |
| Codex CLI | `codex mcp add grinder -- /path/to/grinder` | config checked |
| Cursor | in `.cursor/mcp.json`: `{"mcpServers": {"grinder": {"command": "/path/to/grinder"}}}` | not yet |
| Gemini CLI | in `settings.json`: `{"mcpServers": {"grinder": {"command": "/path/to/grinder"}}}` | not yet |

## 3. Ask for a move

> Load `C:/game/hero.glb` and make a 1-second right jab. Check it and export `hero_jab.glb`.

Your model must already have a skeleton (free auto-rigging: Mesh2Motion). No model yet? Say "use the built-in mannequin".

## 4. Watch it and fix it yourself

Ask your AI to "open the viewer". You get a link to a page that shows your character playing the move:

![The Grinder viewer: drag the dots to fix a pose](docs/media/viewer.jpg)

- **Drag a dot** (hands, feet, hips, chest, head) to fix a pose. Feet on the floor stay put and the body keeps its balance.
- **Undo** anything with Ctrl+Z. Drag a ◆ on the timeline to change timing.
- Can't fix it? Click **Add this frame**, write a note, press **Send**, and tell your AI "check feedback". It gets only what you changed, not every drag.

Grinder keeps its working notes in your user data folder (`~/.local/share/grinder`, `~/Library/Application Support/grinder` or `%APPDATA%\grinder`), never next to your model, so nothing extra ships with your game.

## What the AI sees

Text and numbers, like this:

```
ok 8/9
timing ant 9 strike 2 hold 4 rec 15 peak 5.2m/s f11
clip trunk/r_forearm f6-f8 2cm
```

The 9 checks: feet sliding, going through the floor, losing balance, joints bending the wrong way,
limbs going through the body, sudden pops, jerky swings, attack timing, and clean start/end poses.
AIs that can see images can also ask for one small stick-figure sheet:

![Stick-figure contact sheet](docs/media/contact-sheet.png)

## In your game

The exported `.glb` holds your model plus the new clips. Clips play **in place** by default (your
game code moves the character); add `root_motion` to keep the movement. Add `clips_only` to get just the animations (e.g. 29 KB instead of 441 KB) if your game keeps clips in separate files. The "hit" moment of each
attack is saved so you can trigger effects:

| Engine | Where the hit events are |
|---|---|
| three.js | `clip.userData.events` |
| Godot 4 | `Armature` node → `get_meta("extras")["grinder_events"]` |
| Blender | `Armature` object → custom property `grinder_events` |

Tested with free models (three.js Xbot, Soldier, Michelle; Khronos CesiumMan, RiggedFigure; a VRM 1.0 sample) and Quaternius rigs, including compressed game builds (meshopt, WebP).

## Benchmark

Same request ("20-frame right jab, feet planted, punch at frame 8, check it, export"), same character (Xbot),
same AI (Claude Sonnet in Claude Code), one run each:

| | Grinder | blender-mcp |
|---|---|---|
| Total tokens | **286k** | 481k |
| AI output tokens | **1.7k** | 5.7k |
| Time | **20 s** | 52 s |
| Cost | **$0.19** | $0.23 |
| Export | your clips kept, 30 fps, hit event | one clip, other clips dropped, 24 fps |

Both punches looked about the same. Most of both totals is Claude Code's own instructions, re-read on every
turn; the gap is what each tool adds. One run is a small sample, so treat these as rough numbers.

## Compared to other tools

| Tool | Grinder instead |
|---|---|
| blender-mcp | No Blender, no screenshot loop |
| kimodo-mcp | No GPU or AI model needed; your AI designs the move |
| mixamo-mcp | Makes new moves instead of picking ready-made ones |

## Coming next

2D and pixel-art output (render your 3D moves to sprite sheets).

## License

MIT or Apache-2.0, your choice.

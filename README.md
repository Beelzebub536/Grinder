# Grinder

A small MCP server that lets any AI agent make **3D character animations** (attacks first) with few tokens.
No GPU, no Blender: one ~7 MB Rust binary. The AI writes short goal commands, an IK solver poses the body,
and numeric checks replace screenshots. Output is a GLB that drops into three.js, Godot and Blender.

> Work in progress. Plan 1 (this) is the headless core. Plan 2 adds a browser viewer for drag-to-fix editing.

## How it differs

| Project | What it does | Grinder instead |
|---|---|---|
| blender-mcp | AI drives all of Blender, many screenshots | No Blender, text + numbers, optional single stick-figure image |
| kimodo-mcp | Text-to-motion diffusion model | No GPU or model weights; the agent authors stylized game moves |
| mixamo-mcp | Picks existing Mixamo clips | Creates new moves on your own rig |

## Install

```bash
cargo install --git <this repo url>
```

Then point your MCP client at the `grinder` binary (stdio):

| Client | Config |
|---|---|
| Claude Code | `claude mcp add grinder /path/to/grinder` |
| opencode | `opencode.json`: `{"mcp": {"grinder": {"type": "local", "command": ["/path/to/grinder"]}}}` |
| Codex CLI | `~/.codex/config.toml`: `[mcp_servers.grinder]` then `command = "/path/to/grinder"` |
| Cursor | `.cursor/mcp.json`: `{"mcpServers": {"grinder": {"command": "/path/to/grinder"}}}` |
| Gemini CLI | `settings.json`: `{"mcpServers": {"grinder": {"command": "/path/to/grinder"}}}` |

## Tools

Every tool takes one short string and replies in terse text (cm, degrees, failures only). All schemas together are ~800 tokens.

| Tool | Example |
|---|---|
| `rig` | `load C:/models/hero.glb` → `52 bones, mapped 21/21, height 180cm` |
| `pose` | `f9: rhand at fwd 0.55 up 1.42 ; chest yaw 15` (full language in the tool description) |
| `check` | `""` → `ok 9/9` + timing line, or one line per problem (slide, ground, balance, limits, clip, pop, arc, timing, ends) |
| `inspect` | `f9,f11 rhand,com` → `f9 rhand 55,142,6 com 3,98,0` |
| `contact_sheet` | `every 3 side` → one small PNG of stick figures (optional; for models with vision) |
| `clip` | `list`, `use`, `delete`, `rename` |
| `export` | `punch.glb all` → GLB with your model + clips, in place by default (`root_motion` to keep travel) |

Any rigged humanoid works: Mixamo, Unreal, Rigify and VRM names map automatically; other rigs map by skeleton shape,
and the agent can fix leftovers with `rig map`. Hit moments are exported as `animation.extras.events`
(three.js: `clip.userData.events`) so your game can trigger hit-stop, shake or particles.

Example clips: [`tests/golden/`](tests/golden/).

## Engine notes

- three.js: verified in CI (GLTFLoader parses clips and events; Khronos glTF-Validator: 0 errors, 0 warnings).
- Godot 4, Blender: not checked yet.

## License

MIT OR Apache-2.0, at your option.

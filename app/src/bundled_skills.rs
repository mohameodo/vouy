#![allow(dead_code)]

use std::path::Path;

const MANAGED_VERSION_FILE: &str = ".vouy-managed-version";
pub const PACK_VERSION: &str = "1.7.0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundledSkill {
    pub slug: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub category: &'static str,
    pub version: &'static str,
    pub content: &'static str,
}

static CATALOG: &[BundledSkill] = &[
    BundledSkill {
        slug: "vouy-cross-device",
        name: "vouy-cross-device",
        description: "Smart workflows across macOS, Windows, Linux, and iOS Simulator — native tools, path handling, shells, notifications, and remote engine.",
        category: "System",
        version: PACK_VERSION,
        content: SKILL_CROSS_DEVICE,
    },
    BundledSkill {
        slug: "vouy-office-suite",
        name: "vouy-office-suite",
        description: "Create and edit real .xlsx spreadsheets with formulas and charts, .docx reports, .pptx decks, and .pdf briefs, and showcase them in Preview/Folios.",
        category: "Productivity",
        version: PACK_VERSION,
        content: SKILL_OFFICE_SUITE,
    },
    BundledSkill {
        slug: "vouy-sites-builder",
        name: "vouy-sites-builder",
        description: "Design and build a website or landing page people remember, from the idea to the live check.",
        category: "Web",
        version: PACK_VERSION,
        content: SKILL_SITES_BUILDER,
    },
    BundledSkill {
        slug: "vouy-tides-automation",
        name: "vouy-tides-automation",
        description: "Design, schedule, test, and run recurring Tides automations using the native tides tool.",
        category: "Automation",
        version: PACK_VERSION,
        content: SKILL_TIDES_AUTOMATION,
    },
    BundledSkill {
        slug: "vouy-attention-planner",
        name: "vouy-attention-planner",
        description: "Use the native attention tool (My Attention pages, todos, and databases) to break down goals, track tasks, and maintain project knowledge bases.",
        category: "Planning",
        version: PACK_VERSION,
        content: SKILL_ATTENTION_PLANNER,
    },
    BundledSkill {
        slug: "vouy-mcp-mastery",
        name: "vouy-mcp-mastery",
        description: "Fast, zero-friction MCP server discovery and setup from vendors, the MCP registry, GitHub and npm without wasting turns.",
        category: "Extensions",
        version: PACK_VERSION,
        content: SKILL_MCP_MASTERY,
    },
    BundledSkill {
        slug: "vouy-deep-engineering",
        name: "vouy-deep-engineering",
        description: "Disciplined architecture, root-cause debugging, parallel verification, and clean refactoring for hard software engineering tasks.",
        category: "Engineering",
        version: PACK_VERSION,
        content: SKILL_DEEP_ENGINEERING,
    },
    BundledSkill {
        slug: "vouy-design-motion",
        name: "vouy-design-motion",
        description: "Vouy's design standard: choose a direction, build it without generic AI habits, and check it on desktop and phone.",
        category: "Design",
        version: PACK_VERSION,
        content: SKILL_DESIGN_MOTION,
    },
    BundledSkill {
        slug: "vouy-motion-lab",
        name: "vouy-motion-lab",
        description: "Working recipes for scroll scenes, moving type, galleries and page transitions.",
        category: "Motion",
        version: PACK_VERSION,
        content: SKILL_MOTION_LAB,
    },
    BundledSkill {
        slug: "vouy-3d-stage",
        name: "vouy-3d-stage",
        description: "Real 3D for websites with three.js, from light and materials to phones and loading.",
        category: "Motion",
        version: PACK_VERSION,
        content: SKILL_STAGE_3D,
    },
    BundledSkill {
        slug: "vouy-icon-craft",
        name: "vouy-icon-craft",
        description: "Build bespoke geometric SVG icons with unified stroke weight, optical padding, and zero Lucide/cliché dependency.",
        category: "Design",
        version: PACK_VERSION,
        content: SKILL_ICON_CRAFT,
    },
    BundledSkill {
        slug: "vouy-ui-audit",
        name: "vouy-ui-audit",
        description: "Check a finished page or screen for generated habits, then look at it on desktop and phone.",
        category: "QA",
        version: PACK_VERSION,
        content: SKILL_UI_AUDIT,
    },
    BundledSkill {
        slug: "vouy-design-direction",
        name: "vouy-design-direction",
        description: "Invent the look of a new page, section or theme, or match a picture. The same skill Vouy's design canvas uses.",
        category: "Design",
        version: PACK_VERSION,
        content: SKILL_DIRECTION,
    },
    BundledSkill {
        slug: "vouy-design-parts",
        name: "vouy-design-parts",
        description: "Colors, type, components, phone sizes, icons and marks that stay consistent, on the canvas and in code.",
        category: "Design",
        version: PACK_VERSION,
        content: SKILL_PARTS,
    },
    BundledSkill {
        slug: "vouy-design-effects",
        name: "vouy-design-effects",
        description: "Glass, grain, light and other shader effects on Vouy's canvas and on the web, and how to write new ones.",
        category: "Design",
        version: PACK_VERSION,
        content: SKILL_EFFECTS,
    },
    BundledSkill {
        slug: "vouy-design-build",
        name: "vouy-design-build",
        description: "Turn a Vouy design into code with few tokens: read its spec, map layers to components, compare the result.",
        category: "Design",
        version: PACK_VERSION,
        content: SKILL_BUILD,
    },
];

/// Return the built-in catalog of bundled cross-device skills for `$` autocomplete and Extensions UI.
pub fn catalog() -> &'static [BundledSkill] {
    CATALOG
}

/// Install or update bundled `vouy-*` skills into `~/.vouy/skills` non-destructively.
/// Fast and idempotent: skips disk writes when the managed version marker already matches,
/// and never overwrites a user-owned folder that lacks `.vouy-managed-version`.
pub fn ensure_bundled_skills() {
    let dir = crate::config::skills_dir();
    ensure_bundled_skills_in(&dir);
}

pub fn ensure_bundled_skills_in(skills_root: &Path) {
    if std::fs::create_dir_all(skills_root).is_err() {
        return;
    }
    for skill in CATALOG {
        let dir = skills_root.join(skill.slug);
        let skill_md = dir.join("SKILL.md");
        let marker = dir.join(MANAGED_VERSION_FILE);

        if dir.exists() {
            // Respect user-customized skills that do not carry our managed marker.
            if !marker.is_file() {
                continue;
            }
            if skill_md.is_file()
                && let Ok(current) = std::fs::read_to_string(&marker)
                && current.trim() == skill.version
            {
                continue;
            }
        } else if std::fs::create_dir_all(&dir).is_err() {
            continue;
        }

        if std::fs::write(&skill_md, skill.content).is_ok() {
            let _ = std::fs::write(&marker, format!("{}\n", skill.version));
        }
    }
}

const SKILL_DIRECTION: &str = concat!("---\nname: vouy-design-direction\ndescription: Invent the look of a new page, section or theme, or match a picture. The same skill Vouy's design canvas uses.\nversion: 1.6.0\n---\n\n", include_str!("design/guides/direction.md"), "\n", include_str!("design/guides/match.md"));
const SKILL_PARTS: &str = concat!("---\nname: vouy-design-parts\ndescription: Colors, type, components, phone sizes, icons and marks that stay consistent, on the canvas and in code.\nversion: 1.6.0\n---\n\n", include_str!("design/guides/styles.md"), "\n", include_str!("design/guides/phone.md"), "\n", include_str!("design/guides/vectors.md"));
const SKILL_EFFECTS: &str = concat!("---\nname: vouy-design-effects\ndescription: Glass, grain, light and other shader effects on Vouy's canvas and on the web, and how to write new ones.\nversion: 1.6.0\n---\n\n", include_str!("design/guides/effects-web.md"));
const SKILL_BUILD: &str = concat!("---\nname: vouy-design-build\ndescription: Turn a Vouy design into code with few tokens: read its spec, map layers to components, compare the result.\nversion: 1.6.0\n---\n\n", include_str!("design/guides/build.md"));

const SKILL_CROSS_DEVICE: &str = r#"---
name: vouy-cross-device
description: Smart workflows across macOS, Windows, Linux, and iOS Simulator — native tools, path handling, shells, notifications, and remote engine.
version: 1.0.0
---

# Vouy Cross-Device Workflows

Use this skill whenever a task spans macOS, Windows, Linux, iOS Simulator, or a connected Vouy remote engine.

## 1. Detect the Environment First
- Check the active OS, architecture, and shell before running platform-specific commands.
- **macOS**: Prefer `zsh`, `pbcopy`/`pbpaste`, `open`, `xcrun simctl`, `swiftc`, and `brew`.
- **Windows**: Prefer PowerShell (`pwsh` or `powershell`) with `-NoProfile`, `winget`, and explicit UTF-8 encoding (`[Console]::OutputEncoding = [Text.UTF8Encoding]::UTF8`). Avoid assuming POSIX utilities like `grep`, `sed`, or `awk` exist.
- **Linux**: Check whether the desktop is Wayland or X11 before clipboard or window commands (`wl-copy` vs `xclip`/`xsel`, `xdg-open`).

## 2. Path & Line-Ending Hygiene
- Never hardcode `/` or `\` separators in cross-platform code; use `std::path::PathBuf` (Rust), `path.join` (JS/TS), or `pathlib.Path` (Python).
- On Windows, handle extended-length prefixes (`\\?\`), drive-letter casing (`C:` vs `c:`), and file-locking (close handles before rename/delete, retry briefly on sharing violations).
- Preserve existing line endings (`LF` vs `CRLF`) when editing files in cross-platform repos.

## 3. iOS Simulator & Companion Workflows
- List available runtimes and booted devices via `xcrun simctl list devices available` before launching builds.
- Capture simulator screenshots cleanly (`xcrun simctl io booted screenshot <path>`) to verify UI changes visually.
- When running against a remote Vouy engine or companion device, keep artifact paths relative to the workspace and verify port bindings (`127.0.0.1` vs `0.0.0.0`) intentionally.

## 4. Native Notifications & Non-Blocking Feedback
- For long-running builds, tests, or deploys, report concise progress milestones and avoid blocking the user on interactive prompts that hang headless shells.
"#;

const SKILL_OFFICE_SUITE: &str = r#"---
name: vouy-office-suite
description: Create and edit real .xlsx spreadsheets with formulas and charts, .docx reports, .pptx decks, and .pdf briefs, and showcase them in Preview/Folios.
version: 1.0.0
---

# Vouy Office Suite & Folios

Use this skill when creating, editing, or polishing business documents: `.xlsx`, `.docx`, `.pptx`, and `.pdf`.

## 1. Real Native Formats (Never Fake CSV/TXT)
- **Spreadsheets (`.xlsx`)**: Use `openpyxl` or `xlsxwriter` (Python) or `exceljs` (Node). Always include real Excel formulas (`=SUM(...)`, `=AVERAGE(...)`, `=IF(...)`, `=XLOOKUP(...)`), number formats (`$#,##0`, `0.0%`), frozen header rows, auto-fitted column widths, clean alternating row shading, and embedded native charts where appropriate.
- **Reports (`.docx`)**: Use `python-docx` or `docx` (Node). Structure with consistent heading hierarchy, styled tables, callout boxes, page margins, and clean typography.
- **Presentations (`.pptx`)**: Use `python-pptx` or `pptxgenjs`. Enforce generous whitespace, 16:9 widescreen layout, max 3-5 concise bullets per slide, visual contrast, and native charts/tables rather than dense walls of text.
- **PDF Briefs (`.pdf`)**: Generate clean HTML/CSS print layouts rendered via headless browser / WeasyPrint, or `reportlab`, with explicit `@page` margins, page numbers, and crisp vector typography.

## 2. Verification & Preview/Folios Showcase
- After generating a document, verify it opens cleanly and has zero formula errors (`#REF!`, `#DIV/0!`, `#VALUE!`) or clipped layouts.
- Save outputs in a predictable workspace location (e.g., `deliverables/` or the user's requested path) and open or reference the file so the user can inspect it immediately in Vouy's built-in Preview / Folios pane.

## 3. Data Integrity
- Never fabricate metrics when the user provided source data; label any illustrative or projected numbers clearly as projections.
"#;

const SKILL_SITES_BUILDER: &str = include_str!("skills/sites.md");

const SKILL_TIDES_AUTOMATION: &str = r#"---
name: vouy-tides-automation
description: Design, schedule, test, and run recurring Tides automations using the native tides tool.
version: 1.0.0
---

# Vouy Tides Automations

Use this skill when building, scheduling, testing, or debugging recurring workflows with Vouy's native `tides` tool.

## 1. Design Resilient Automations
- Give every Tide a clear, descriptive name, an explicit workspace/directory, and a self-contained prompt that does not rely on ephemeral chat context.
- Specify exact inputs, expected output format, and failure behavior (e.g., what to do if an API is unreachable or there are no new items to report).
- Choose an appropriate schedule (cron expression or interval) and confirm timezone expectations with the user when wall-clock timing matters.

## 2. Use the Native `tides` Tool
- Always inspect existing Tides before creating a new one to avoid duplicates.
- Prefer creating/updating Tides via the native `tides` tool rather than ad-hoc OS cron/launchd scripts unless the user explicitly asks for system-level cron.

## 3. Test Before Trusting
- Dry-run or trigger a manual test execution right after creating or editing a Tide.
- Inspect the run output and logs to confirm:
  - Required credentials, CLI tools, and paths resolve cleanly in the non-interactive Tide environment.
  - Output is concise, actionable, and free of noisy boilerplate.
"#;

const SKILL_ATTENTION_PLANNER: &str = r#"---
name: vouy-attention-planner
description: Use the native attention tool (My Attention pages, todos, and databases) to break down goals, track tasks, and maintain project knowledge bases.
version: 1.0.0
---

# Vouy My Attention Planner

Use this skill to organize complex goals, roadmaps, research notes, and task trackers inside Vouy's native **My Attention** workspace using the `attention` tool.

## 1. Structure Knowledge Cleanly
- **Pages**: Use for specs, architecture decisions, meeting notes, and living project briefs. Keep headings scannable and link related items.
- **Todos / Tasks**: Break ambiguous goals into concrete, verb-led deliverables with clear acceptance criteria and priority/status.
- **Databases**: Use structured rows and typed columns (Status, Priority, Owner, Due Date, Area, Links) for backlogs, content calendars, bug trackers, and CRM/launch boards.

## 2. Keep State Synchronized
- Before creating a new page or database, inspect existing My Attention items so you extend the user's current structure instead of creating fragmented duplicates.
- Update task statuses as milestones complete so My Attention stays a truthful single source of truth.

## 3. Actionable Decomposition
- When breaking down a large goal:
  1. Define the target outcome in 1-2 sentences.
  2. Group work into 3-5 logical milestones.
  3. List concrete next actions that can be executed immediately.
"#;

const SKILL_MCP_MASTERY: &str = r#"---
name: vouy-mcp-mastery
description: Fast, zero-friction MCP server discovery and setup from vendors, the MCP registry, GitHub and npm without wasting turns.
version: 1.0.0
---

# Vouy MCP Mastery

Use this skill when discovering, installing, configuring, or troubleshooting Model Context Protocol (MCP) servers in Vouy.

## 1. Fast Discovery Without Wasted Turns
- Identify the exact service or capability needed (e.g., Postgres, Linear, Notion, Figma, Playwright, GitHub, Cloudflare).
- Prefer official or widely maintained packages from npm (`@modelcontextprotocol/server-*`, vendor official packages), the official registry at registry.modelcontextprotocol.io, or verified GitHub repos.
- Check prerequisites (`node`/`npx`, `uvx`/`python`, `docker`) in a single quick check before writing config.

## 2. Clean Configuration & Secret Hygiene
- Configure stdio or HTTP/SSE MCP servers cleanly in Vouy's MCP settings with explicit `command`, `args`, and `env` keys.
- Never hardcode or echo real API keys/tokens into chat logs or committed repo files; prompt the user to supply secrets via environment variables or Vouy's secure settings UI.
- On Windows, account for `cmd /c npx ...` or resolved executable paths when spawning stdio MCP servers if `npx` is a `.cmd` shim.

## 3. Smoke-Test Immediately
- Verify the MCP server starts cleanly, completes handshake/tool listing, and responds to one read-only tool call before declaring setup complete.
- If startup fails, inspect stderr for missing runtime, wrong package name, or invalid env var and fix directly.
"#;

const SKILL_DEEP_ENGINEERING: &str = r#"---
name: vouy-deep-engineering
description: Disciplined architecture, root-cause debugging, parallel verification, and clean refactoring for hard software engineering tasks.
version: 1.0.0
---

# Vouy Deep Engineering

Use this skill for complex architecture, stubborn bugs, performance regressions, concurrency issues, and multi-file refactors.

## 1. Understand Before Editing
- Read the surrounding module, call sites, data flow, and tests before proposing changes.
- Form a falsifiable hypothesis for any bug; reproduce it or trace the exact invariant violation before patching. Never ship blind symptom-masking workarounds.

## 2. Disciplined Implementation
- Make minimal, well-scoped, idiomatic changes that match the repository's existing patterns and error-handling conventions.
- Watch out for edge cases: empty inputs, Unicode/UTF-8 boundaries, cross-platform paths, race conditions, lock ordering, resource cleanup, and backward compatibility of persisted state.
- Avoid over-engineering: prefer clear, composable functions over unnecessary abstraction layers.

## 3. Parallel Verification & Proof
- Run the fastest targeted checks first (`cargo test <module>`, `cargo check`, `bun test`, `pytest -k ...`, typecheck/lint), then broader suite verification.
- Add focused regression tests for every bug fix and non-trivial behavior change.
- Report concrete verification results honestly — never claim tests passed without running them.
"#;

const SKILL_DESIGN_MOTION: &str = r#"---
name: vouy-design-motion
description: Vouy's design standard for sites, apps and components. Use for any new or changed UI, to choose a direction, build it without generic AI habits, and check it on desktop and phone.
version: 1.4.0
---

# Design without slop

Slop is a choice made by reflex. If it could be pasted into an unrelated product unchanged, it is wrong here.

## 1. Know what is there
- Run `design_tokens`. If the project has a style or a DESIGN.md, that style wins over everything below.
- Name four things before any code: who uses it, the one thing they came to do, the main action, and one visual idea that could only belong to this product.
- The user's words beat this file. Ask only when two directions are truly open. Otherwise choose, say so in one line, and build.

## 2. Start building right away
- Do NOT chain-open overlapping skills (`vouy-sites-builder`, `vouy-motion-lab`, `vouy-3d-stage`, or multiple `design_library` entries).
- Start writing real code within 1 to 2 tool calls, split into clean modular files (`index.html`, `styles.css`, `app.js`) so each call stays small and fast.
- Write CSS, JS, and WebGL/Three.js animations directly in code; only use the `motion` tool if the user explicitly asks for an editable `.motion.json` file.
- Verify once with built-in `preview_audit` on desktop and phone. Never search for, run, or install `aside`, `playwright`, `puppeteer`, `chromium`, or `google-chrome`.

## 3. Colour and surface
- One background, one text colour, one or two surface steps. Let pictures and content bring the colour.
- One accent with one job, at most about three times on a screen.
- Text hierarchy from one colour at about 100, 65 and 50 percent, each at least 4.5:1 on its real surface.
- Separate by space first, then lightness, then a hairline. A shadow only for what floats.

## 4. Type
- One family with two or three weights. A second only for a real second role. Never the default pick.
- Few, clear steps, each at least 1.3 times the last, such as 54, 36, 16, 14.
- Tracking 0 up to 17px, -0.02em near 28px, -0.03em from 36px. Line height 1.1, 1.2, then 1.5 for reading.
- Balance headings. Keep reading text under 65 characters a line.

## 5. Layout
- Tight inside a group (6 to 24), far between groups (80 to 200). That jump does the work of boxes.
- Show the real product or content in the first screen.
- Change the shape of sections. Not three equal cards, and not the same row again.
- Pictures keep their own ratio, undimmed. Reserve their space so nothing jumps.
- One corner size per role. An inner corner is the outer one minus the padding.

## 6. Motion
- It explains a change or it goes. 150 to 250 ms for hover and menus, up to 300 ms for panels, and out faster than in.
- Move only transform and opacity, with a strong ease-out such as `cubic-bezier(.19,1,.22,1)`.
- Content is visible before any script runs. Honour `prefers-reduced-motion`.
- On hover change one thing. Never lift, grow and glow together.

## 7. Words
- Headline up to 10 words, buttons two or three that name the action, sentence case, no em dashes.
- No invented customers, numbers, quotes or logos. If proof is missing, leave the section out.

## 8. Do not reach for
Gradient headlines, purple to blue, glow blobs, glass everywhere, small capitals labels above headings, status dots, icon tiles in a grid, boxes in boxes, numbered feature rows, sparkle and rocket icons, emoji as icons, thin grey text.

## 9. Finish every state
Hover, focus, pressed, disabled, loading, empty, error, long text, no pictures, 360 px wide, keyboard only. Real labels on inputs, a landmark for each region, one `<h1>`.

## 10. Look before you say done
1. `slop_check` on what you changed. Fix it, or keep a hit on purpose.
2. `preview_audit` on the running page. Look at both pictures, not only the numbers: what is seen first, what overlaps, what is empty, what is cut.
3. Fix the three worst things and look again.
4. Take one thing away.
"#;

const SKILL_MOTION_LAB: &str = include_str!("skills/motion.md");

const SKILL_STAGE_3D: &str = include_str!("skills/stage3d.md");

const SKILL_ICON_CRAFT: &str = r#"---
name: vouy-icon-craft
description: Build bespoke geometric SVG icons with unified stroke weight, optical padding, and zero Lucide/cliché dependency.
version: 1.1.0
---

# Vouy Bespoke SVG Icon Craft

Never import `lucide-react` or drop cliché spark/bolt/brain/chip/wand icons.

## Rules
- Fixed square grid: `viewBox="0 0 24 24"`, `fill="none"`, `stroke="currentColor"`, `stroke-width="1.5"` (or `1.75` for 14–16px UI icons), `stroke-linecap="round"`, `stroke-linejoin="round"`.
- Optical safe zone: keep all geometry inside `3..21` (`3px` padding); align horizontal/vertical strokes on half-pixel or integer grid for crispness.
- Max 3–5 geometric primitives per icon (`path`, `line`, `circle`, `rect`). Keep the visual weight consistent across the entire icon set.
- Default buttons are typographic — add an icon only when it speeds recognition, never for decoration.
- Mark decorative SVGs `aria-hidden="true"`.
"#;

const SKILL_UI_AUDIT: &str = r#"---
name: vouy-ui-audit
description: Check a finished page or screen for generated habits, then look at it on desktop and phone.
version: 1.4.0
---

# Vouy UI Visual & Anti-Slop Audit

Run before finishing any UI change:
1. Run `slop_check` on what you changed. Fix each hit, or keep it on purpose and say why.
2. Run `preview_audit` and look at both pictures, desktop (`1440×900`) and phone (`390×844`):
   - Zero console errors or broken images/fonts.
   - Zero horizontal overflow (`document.documentElement.scrollWidth <= window.innerWidth`).
   - Hero fits cleanly above the fold without awkward voids.
   - Concentric corner radii verified (`inner = max(0, outer - padding)`).
   - No washed-out media, stacked filter bars, raw `<select>`/`range`, or clipped `<canvas>`/WebGL frames.
   - Contrast verified (WCAG 4.5:1 / APCA Lc 75 body).
3. Test primary interactions and keyboard focus rings, then report exact checks run.
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_cross_device_and_design_skills() {
        let items = catalog();
        assert_eq!(items.len(), 16);
        for item in items {
            assert!(item.slug.starts_with("vouy-"));
            assert!(item.content.contains(&format!("name: {}", item.name)));
            assert!(item.content.contains("description:"));
        }
    }

    #[test]
    fn ensure_bundled_skills_installs_updates_and_respects_user_owned() {
        let root = std::env::temp_dir().join(format!(
            "vouy-bundled-skills-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        // Pre-create a user-owned skill with the same slug (no managed version marker)
        let custom_dir = root.join("vouy-cross-device");
        std::fs::create_dir_all(&custom_dir).unwrap();
        std::fs::write(custom_dir.join("SKILL.md"), "USER CUSTOM SKILL").unwrap();

        ensure_bundled_skills_in(&root);

        // User-owned skill must NOT be overwritten
        assert_eq!(std::fs::read_to_string(custom_dir.join("SKILL.md")).unwrap(), "USER CUSTOM SKILL");
        // Other managed skills must be installed with SKILL.md and marker
        let sites_dir = root.join("vouy-sites-builder");
        assert!(sites_dir.join("SKILL.md").is_file());
        assert_eq!(std::fs::read_to_string(sites_dir.join(MANAGED_VERSION_FILE)).unwrap().trim(), PACK_VERSION);

        // Simulate older managed version -> should update
        std::fs::write(sites_dir.join("SKILL.md"), "OLD CONTENT").unwrap();
        std::fs::write(sites_dir.join(MANAGED_VERSION_FILE), "0.9.0\n").unwrap();
        ensure_bundled_skills_in(&root);
        assert!(std::fs::read_to_string(sites_dir.join("SKILL.md")).unwrap().contains("# Build a site worth remembering"));
        assert_eq!(std::fs::read_to_string(sites_dir.join(MANAGED_VERSION_FILE)).unwrap().trim(), PACK_VERSION);

        let _ = std::fs::remove_dir_all(&root);
    }
}

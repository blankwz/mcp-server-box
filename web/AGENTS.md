---
description: Frontend UX simplicity, progressive disclosure, lazy-mount performance, and UI token guardrails for mcp-server-box web UI.
---

# Web UI Engineering & UX Guardrails

## Information Architecture & Interaction Simplicity
- **Progressive disclosure over clutter**: Default to compact icon/summary triggers with rich hover preview tooltips; on click, open a focused single-item view (use tabs to switch items rather than stacking multiple complex diagrams/panels at once).
- **Categorize settings by feature, never dump into `...`**: Place each scheme/feature's dedicated settings inside its own route or feature panel. Keep top-right overflow (`...`) menus strictly for active-session actions (export/clear) and hide them when there is nothing to act on.
- **Hide empty decorative widgets**: Do not render empty placeholder cards or static non-interactive status tag walls (e.g., unexecuted tool lists, empty context boxes, or duplicate starter workflows). Render context/tool panels dynamically only when real items exist.
- **Zero duplicate controls**: Keep a single canonical entry for each action (e.g., `新建对话` in the left sidebar only; model selection in the chat composer footer opening upward via `placement="topLeft"`, never duplicated in the top toolbar).
- **Sensible defaults**: Direct chat defaults to `协作执行 (agent)` mode; mode switching (`协作执行 / 纯问答 / 对比`) belongs inside the right-side Toolbox rather than crowding the top toolbar.

## Memory & Cross-View Reliability
- **Lazy-mount heavy subtrees in exclusive views**: Heavy components such as `WorkspaceFileTree` must stay unmounted by default (zero API fetch and zero tree DOM in memory). Mount them only after explicit user click inside an exclusive full-panel view with a back button, and unmount on return/close.
- **Host cross-view modals at page root**: Modals and drawers reachable from multiple sections/tabs (e.g., Bot settings drawer, Custom Instructions modal, Gemini Web modals) must be mounted at the page root (`ChatHubPage`), never inside conditionally-unmounted child panes.
- **Accurate route & mode targeting**: Verify every `navigate(...)` target exists (e.g., Magpie gateway settings is `navigate('plugin', { id: 'magpie-gateway' })`, not a `SettingsPage` tab). When opening a modal for a specific backend mode (Chrome extension vs. Go sidecar), pass an explicit mode override so the modal matches the clicked tab rather than stale global state.
- **Demo mode schema parity**: Keep read-only `GET` responses in `web/src/demoData.ts` schema-complete (e.g., `PoliciesOverview` returns `{ policies: [...] }`, `WebAiSiteProfile` includes `behavior` & array `selectors`, `OAuthClientItem` includes `allowed_workspaces` & `redirect_uris`) while preserving the write-block guardrail in `?demo=1`.

## Design System & Lint Gates
- **Strict `ui-lint` compliance**: Zero raw hex colors in `.tsx`/`.css`, zero new inline `style={{...}}`, zero numeric `fontSize` props; use only semantic `--mb-*` tokens defined in `web/src/theme/tokens.v3.ts`.
- **Verify before handoff**: Run `npm --prefix web run verify` (`check:gate`, `typecheck`, `lint:ui`, `test`, `build`) and visually verify interactive flows in a live browser preview with 0 console errors.

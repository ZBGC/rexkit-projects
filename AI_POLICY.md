# AI Usage Policy

This policy is inspired by [Ghostty's AI Usage Policy](https://github.com/ghostty-org/ghostty/blob/main/AI_POLICY.md).
AI tools are welcome here when used thoughtfully — what is **not** welcome is unreviewed, low-effort AI slop that shifts the review burden onto maintainers.

## Rules for Contributors

1. **All AI usage in any form must be disclosed.**
   In your pull request or issue, state which tool(s) you used (e.g., Antigravity, Claude Code, Codex, Cursor, Copilot) and the extent to which your change was AI-assisted.
2. **You must fully understand every line you submit.**
   If you cannot explain what your change does, why it is designed that way, and what edge cases it affects *without* asking an AI to answer for you, do not open the pull request.
3. **Human-in-the-loop editing is required for issues and PR descriptions.**
   Do not paste raw, overly verbose LLM prose. Review, verify, and trim descriptions to be concise and accurate.
4. **No AI-generated binary media** (logos, screenshots, recordings) in PRs unless explicitly requested by a maintainer.
5. **Run all local checks before opening a PR.**
   `cargo fmt --check`, `cargo clippy -- -D warnings`, and `cargo test` must pass locally first.

## Why This Policy Exists

This is **not** an anti-AI stance — maintainers use AI coding assistants too. The goal is simple: respect the human reviewer's time by treating AI as a power tool, never a substitute for understanding your own code.

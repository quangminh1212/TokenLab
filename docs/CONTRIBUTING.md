# Contributing to TokenLab

Thank you for your interest in contributing to TokenLab! This document provides guidelines and instructions for contributing.

## Code of Conduct

- Be respectful and inclusive
- Provide constructive feedback
- Focus on what is best for the community
- Show empathy towards other community members

## Getting Started

### Prerequisites

- Rust stable (1.85 or newer) with `cargo`
- Node.js 22 and npm (only for the web UI in `web/`; CI uses Node 22)
- Git

### Setup

1. Fork the repository
2. Clone your fork:
   ```bash
   git clone https://github.com/YOUR_USERNAME/TokenLab.git
   cd TokenLab
   ```
3. Build the web UI (the Rust server embeds `web/dist`):
   ```bash
   cd web && npm ci && npm run build
   ```
4. Check the Rust backend (fast, no release build):
   ```bash
   cd rust && cargo check --tests
   ```

## Development Workflow

### Branch Naming

- `feature/` - New features
- `fix/` - Bug fixes
- `docs/` - Documentation changes
- `refactor/` - Code refactoring
- `test/` - Test additions/changes

### Commit Messages

Follow conventional commits format:

```
type(scope): subject

body

footer
```

Types:
- `feat`: New feature
- `fix`: Bug fix
- `docs`: Documentation changes
- `style`: Code style changes (formatting, etc.)
- `refactor`: Code refactoring
- `test`: Test changes
- `chore`: Build process or auxiliary tool changes

Example:
```
feat(claude-code): add support for new session format

- Update parser to handle new JSONL format
- Add tests for new format
- Update documentation
```

### Pull Request Process

1. Update documentation if needed
2. Add tests for new features or bug fixes
3. Ensure all tests pass: `cargo test` in `rust/`
4. Ensure the UI builds: `npm run build` in `web/`
5. Update the root `CHANGELOG.md` (the only changelog; CI checks it against `rust/Cargo.toml`)
6. Submit a pull request with a clear description

### Code Style

- Backend code is Rust (run `cargo fmt` and keep `cargo check --tests` warning-free); the UI is Astro in `web/`
- Follow existing code style
- Add doc comments (`///`) for public functions
- Keep functions small and focused
- Write meaningful variable names

### UI changes

- UI changes in `web/` must follow `.claude/skills/frontend-design` and `docs/DESIGN.md`.
- Keep the logo-derived teal palette and the light and dark themes; avoid the generic tells listed in the brief.
- Run `npm run build` in `web/` before committing; the Rust server embeds `web/dist`.

## Testing

### Running Tests

```bash
cd rust
cargo test
```

Set `TOKENLAB_SKIP_WEB_BUILD=1` to skip the UI build in `build.rs` when `web/dist` is already built (this is what CI does).

### Writing Tests

- Write tests for new features
- Test edge cases
- Keep tests independent
- Use descriptive test names

## Adding New Agent Support

To add support for a new AI agent:

1. Create a parser module in `rust/src/agents/` (for example `rust/src/agents/<agent_name>.rs`)
2. Implement it following the existing agent parsers there
3. Register the agent in the agent registry under `rust/src/agents/`
4. Add tests for the new agent
5. Update documentation

## Documentation

### Updating README

- Keep installation instructions up to date
- Document new features
- Update supported agents list
- Add examples for new functionality

### API Documentation

- Update doc comments for public APIs
- Document new endpoints in HTTP API section
- Keep data model documentation current

## Security

Report vulnerabilities privately through GitHub security advisories, not public issues. See [SECURITY.md](SECURITY.md).

## Issue Reporting

When reporting issues:

1. Use the issue template
2. Provide clear steps to reproduce
3. Include environment information (OS, TokenLab version, etc.)
4. Add relevant logs or error messages
5. Label issues appropriately

## License

By contributing, you agree that your contributions will be licensed under the MIT License.

## Questions?

Feel free to open an issue for questions or discussion.

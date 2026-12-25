# Third-party skills

Copied unmodified from the commits below (each folder also carries the upstream `LICENSE`).
`sk-lead` is our own.

| Skills | Source | Commit | License |
|---|---|---|---|
| `impeccable` 4.13.20 | https://github.com/pbakaus/impeccable (`.claude/skills/impeccable`) | `dfc1d237aa85aace4f0a0b5d3dfd14a41626803a` | Apache-2.0 |
| `better-accessibility`, `better-colors`, `better-interface`, `better-layout`, `better-typography`, `better-ui`, `better-writing` | https://github.com/jakubkrehel/skills (`skills/`) | `2c72762dbc0c87b787ee4ec3e8c9de2579e57c5a` | MIT |

Notes:
- Impeccable is installed without its hooks and without its `impeccable-*` agents.
- Its launcher downloads engine 0.1.55 to `~/.impeccable` on first use and checks the SHA-256
  against `impeccable/scripts/engine-checksums.txt`.
- `better-motion` is not installed, so `better-interface` reports motion as `Not reviewed`.

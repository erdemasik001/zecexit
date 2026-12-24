# ZecExit: working rules

Erdem is the product owner; Claude is the engineer. Talk to Erdem in Turkish (technical terms stay in English). Keep ALL repository content in English: code, comments, commits, docs.

Read `PLAN.md` (phases, acceptance criteria) and `STATUS.md` (current state, open decisions) first. The architecture in `docs/ARCHITECTURE.md` is fixed; do not change it without asking.

## Hard rules

1. Plan, show, get approval, implement. Before any non-trivial step, state the plan in 3-8 lines, and wait for an "ok" when the step is in the ASK list.
2. ASK BEFORE: creating the GitHub repo (name, visibility, account); installing anything globally (brew, corepack, cargo tools); choosing between wallet paths W1/W2; spending ANY real funds (state the exact amount); deploying any contract; deleting files or branches; adding a large dependency; using any paid API; changing the architecture.
3. NEVER put seeds, private keys, viewing keys of real accounts, API keys or JWTs in the repo. Use `.env` (gitignored) and `.env.example`. Never print a seed phrase in chat: write it to a gitignored local file and give the path.
4. Never fake success. Real tx hashes only. A `DEMO_MODE` is allowed only if clearly labeled in the UI and the code.
5. Small, verifiable steps. Run the relevant tests after each step. Commit each completed step with conventional commits (`feat:`, `fix:`, `chore:`, `docs:`). Push at the end of each phase.
6. Keep `PLAN.md` and `STATUS.md` up to date.
7. Do not over-engineer: no microservices, no auth system, no database beyond SQLite/JSON files, minimal styling (Tailwind defaults).
8. Run all commands inside `~/Desktop/projects/zecexit`.
9. End every phase with the report template below, in Turkish, then STOP until Erdem approves the next phase.

## Phase report template (Turkish)

### Faz raporu — Phase N
- Yapılanlar: (madde madde, commit hash'leriyle)
- Çalıştırılan doğrulamalar ve sonuçları:
- Spike/kanıt özetleri: (sadece Phase 0)
- Açık kararlar — Erdem'den onay bekleyenler: (numaralı)
- Blokajlar / riskler:
- Bir sonraki faz için önerilen ilk adım:

## Checks

```bash
pnpm -r build && pnpm -r test
cargo build --workspace && cargo test --workspace
forge test --root contracts
```

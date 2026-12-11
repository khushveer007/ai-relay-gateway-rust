# Project Milestones: AI Relay Gateway

## v1.0 HeroUI v3 Console Redesign (Shipped: 2026-12-11)

Completed 2026-12-11 with four phases and 13 plans. The plans defined 40 tasks, including three operator checkpoints. All 27 requirements passed. [Roadmap](milestones/v1.0-ROADMAP.md) · [Requirements](milestones/v1.0-REQUIREMENTS.md) · [Audit](milestones/v1.0-MILESTONE-AUDIT.md)

- Established approved design contracts and shared HeroUI v3 defaults, sign-in and responsive navigation.
- Migrated provider and key management, ordered routing, model and price discovery, and error rules.
- Migrated monitoring and administration with accessible charts, live and durable logs, gateway health, persisted settings and backup workflows.
- Removed the superseded UI layer and verified the full console against an isolated SQLite gateway. The browser suite passed 155 cases and operator acceptance covered keyboard and Orca.
- Verified the embedded console and authenticated SSE on native, amd64 and arm64 builds.

Implementation and phase evidence span 3536ed9 through 2b4cb3a on December 10–11, 2026. The range changed 119 files with 15,035 additions and 4,353 deletions.

The next milestone starts with fresh requirements.

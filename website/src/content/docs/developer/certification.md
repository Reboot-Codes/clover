---
title: Getting Certified
description: Overview of the Works with C.L.O.V.E.R.™ verification tiers, enrollment steps, badge usage rules, and revocation policy.
---

:::note[Program Status]
The **Works with C.L.O.V.E.R.™** verification registry is not yet open for submissions while C.L.O.V.E.R. is in heavy development. See [/works-with-clover/](/works-with-clover/) for current status.
:::

The **Works with C.L.O.V.E.R.™** program gives hardware makers, firmware authors, and app developers a transparent, verifiable way to communicate compatibility and safety with C.L.O.V.E.R.™ rigs.

---

## 1. The Three Verification Tiers

| Tier | Label | Badge Color & Bar | Requirements |
| --- | --- | --- | --- |
| **Tier 1** | **Compatible with C.L.O.V.E.R.™** | Yellow (1/3rd bar) | Self-attested compatibility with the documented C.L.O.V.E.R.™ APIs or bus/manifest schemas. No central registry entry required. |
| **Tier 2** | **Verified / Works with C.L.O.V.E.R.™** | Blue (2/3rds bar) | GPG-signed `manifest.clover.json` entry merged into **Awesome-Clover** (repo is WIP), confirming identity, source availability, and manifest/schema compliance. |
| **Tier 3** | **Certified for C.L.O.V.E.R.™** | Green (3/3rds bar) | Full **C.O.R.E.™** audit (electrical, firmware/software, and permission-scope review) with a published test writeup. |

---

## 2. How to Enroll & Level Up

1. **Tier 1 — Compatible (Immediate Self-Attestation):**
   - Ensure your project follows the applicable C.L.O.V.E.R.™ specifications and displays your own branding prominently without implying ReCorp LLC endorsement.
   - Embed the dynamic Tier 1 SVG badge snippet in your repository `README.md` or product page, linking back to your canonical `clover.recorp.cc/works-with-clover/verify/...` record once live.
2. **Tier 2 — Verified (Awesome-Clover PR):**
   - Prepare a `clover.toml` manifest entry for your repository and RFQDN.
   - **GPG-sign** your commits and pull request to the **Awesome-Clover** registry repository.
   - Once reviewed and merged, your project is listed in the registry and eligible to display the Blue (`2/3` bar) Tier 2 badge.
3. **Tier 3 — Certified (C.O.R.E.™ Audit):**
   - Maintain an active Tier 2 entry for your reference module, firmware, or hardware assembly.
   - Request a **C.O.R.E.™** audit from ReCorp LLC, providing schematics, BOM, firmware/source, and test instructions for the target commit/version.
   - Upon passing review and publishing the audit test writeup, your entry is promoted to Tier 3 (`#7CCF9E`, `3/3` bar) for that audited version.

---

## 3. Badge & Physical Packaging Rules

All badge usage is governed by [TRADEMARKS.md](https://git.reboot-codes.com/Reboot-Codes/clover/src/branch/main/TRADEMARKS.md):

- **Minimum Dimensions:** Badges must remain legible and never be scaled below **20 px** in height for digital embeds or **12 mm** in height for physical print.
- **No Color Modifications:** Do not recolor, restyle, or alter badge bars. The ReCorp Mint colorway (**`#7CCF9E`**) is strictly reserved for **Tier 3 (Certified)** artifacts.
- **24-Hour Refresh Window:** Cached or mirrored digital badges must be served live or refreshed within **24 hours** of any registry status change, and must link to their canonical `clover.recorp.cc/works-with-clover/verify/...` record.
- **Physical PCB Packaging & Convention Cards:**
  - Printing a **Works with C.L.O.V.E.R.™** badge on physical PCB silkscreens, retail/kit packaging, or convention cards requires an **active Tier 2 or Tier 3** registry entry.
  - Physical prints **must** state the exact audited **version or commit** (for example, `v1.2.0` or short git SHA) alongside the badge.

---

## 4. Revocation & Security Disclosures

**ReCorp LLC** reserves the right to immediately downgrade or revoke **Tier 2** or **Tier 3** verification status—and update the live badge endpoint accordingly—if any of the following occur:

- A maintainer's **GPG signing key** is compromised, revoked, or rotated without re-verification.
- A **critical electrical, thermal, mechanical, or safety flaw** is discovered in the hardware, firmware, or reference design.
- A repository **violates AGPL-3.0** licensing obligations or bypasses C.L.O.V.E.R.™ **permission-scope / trust** rules.

To report a security or safety issue affecting a listed project, please contact **ReCorp LLC** via [email](mailto:hello+security@reboot-codes.com).

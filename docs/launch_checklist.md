# MindCap.uk — Product Launch Checklist

> **Domain**: MindCap.uk · **Product**: MindCap v1.1 — Private AI Meeting Recorder (Windows)
> **Pricing Model**: One-time purchase (no subscription — per previous cost analysis)

---

## 1. Legal & Business Formation

- [ ] Register a business entity (Ltd company via Companies House if selling in the UK)
- [ ] Draft **Terms of Service** and **Privacy Policy** (GDPR-compliant — mandatory for .uk)
- [ ] Draft a **Refund / Returns Policy** (digital goods — consider 14-day cooling-off under UK Consumer Rights Act 2015)
- [ ] Draft an **End-User Licence Agreement (EULA)** for the desktop app
- [ ] Check if you need to register for **VAT** (threshold is £90k but you may want voluntary registration for credibility)
- [ ] Set up a **business bank account** for revenue
- [ ] Get **ICO registration** (UK data protection — required if handling any personal data, currently £35/year for micro orgs)

## 2. Domain & DNS

- [ ] Verify ownership of **MindCap.uk** and lock the domain
- [ ] Point DNS A/AAAA records to VPS IP
- [ ] Set up **SSL/TLS** (Let's Encrypt via Certbot or Caddy auto-TLS)
- [ ] Configure **SPF, DKIM, DMARC** records for email deliverability
- [ ] Consider also registering **mindcap.co.uk** as a defensive domain

## 3. Website (MindCap.uk)

- [ ] **Landing page** — hero section, feature highlights, demo video/GIF, pricing, CTA
- [ ] **Pricing / Buy page** — clear one-time price, feature breakdown, payment button
- [ ] **Download page** — post-purchase installer download (or email delivery)
- [ ] **Documentation / Getting Started** — prerequisites (FFmpeg, GPU), first-time setup guide
- [ ] **FAQ page** — common questions (privacy, GPU requirements, supported platforms, etc.)
- [ ] **Contact / Support page** — support email, maybe a simple form
- [ ] **Legal pages** — Terms of Service, Privacy Policy, EULA, Refund Policy
- [ ] **SEO basics** — meta tags, Open Graph, structured data, sitemap.xml, robots.txt
- [ ] Use existing beta.auromind.co.uk design assets / branding or create new MindCap branding

## 4. Payment Processing

- [ ] Set up a payment provider — **Stripe**, **Paddle**, or **Gumroad**
  - Paddle/Gumroad act as Merchant of Record (handles VAT for you — huge simplification for UK/EU sales)
  - Stripe gives more control but you handle VAT yourself
- [ ] Configure product listing with one-time purchase price
- [ ] Set up **licence key generation** (or use payment provider's built-in system)
- [ ] Build a licence key validation flow into the app (or keep it simple with download-after-purchase)
- [ ] Test the full purchase → download → install → activate flow end-to-end
- [ ] Set up **webhook handling** for payment confirmations, refunds, chargebacks

## 5. Product Packaging & Distribution

- [ ] Finalize the **installer** (Inno Setup — already built, verify it's production-ready)
- [ ] **Code-sign the .exe and installer** — essential to avoid Windows SmartScreen warnings
  - Get an EV code signing certificate (e.g., from Sectigo, DigiCert) or standard OV cert
  - Without this, most users will see "Windows protected your PC" — huge conversion killer
- [ ] Set up an **auto-update mechanism** (Squirrel, custom update-checker, or manual)
- [ ] Bundle FFmpeg with the installer or provide a one-click install step
- [ ] Decide on the **bundled LLM model** situation:
  - Currently requires user's own OpenRouter API key — is this the UX you want for paying customers?
  - Consider: pre-funded API credits, built-in key with rate limits, or keep BYOK
- [ ] Decide on **HuggingFace token** requirement for diarization — same UX question
- [ ] Create a proper **app icon** and **branding assets** (installer banner, tray icon, etc.)
- [ ] Set `AppPublisher`, `AppVersion`, and URLs in `installer.iss` to point to MindCap.uk

## 6. Licensing & Activation

- [ ] Decide on a licensing model:
  - **Simple**: Download link emailed after purchase (no licence key — easy to pirate)
  - **Licence key**: Key entered on first launch, validated against a server
  - **Hardware-locked**: Key tied to machine ID (more anti-piracy, more support burden)
- [ ] Build licence validation into the app if going with keys
- [ ] Set up a licence management backend (or use Paddle/Gumroad/Keygen.sh)

## 7. User Experience & Onboarding

- [ ] Create a **first-run wizard** in the app (walk user through setup: API key, HF token, model selection)
- [ ] Write **in-app tooltips / help text** for non-technical users
- [ ] Test the full journey: purchase → download → install → configure → first recording → view notes
- [ ] Ensure the **dashboard** looks polished and production-ready
- [ ] Add an **About** dialog with version, website link, support email

## 8. Support & Customer Success

- [ ] Set up a **support email** (e.g., support@mindcap.uk)
- [ ] Consider a lightweight help desk (Crisp, Intercom, or just a shared inbox)
- [ ] Write a **troubleshooting guide** (common issues: no GPU, FFmpeg missing, SmartScreen, etc.)
- [ ] Set up **error reporting / telemetry** (opt-in only, GDPR-compliant) to catch crashes
- [ ] Create a **changelog** page or file for version updates

## 9. Marketing & Launch

- [ ] Create a **demo video** (screen recording showing the full flow: record → stop → notes appear)
- [ ] Write a **launch announcement** / press release
- [ ] Prepare social media posts (Twitter/X, LinkedIn, Reddit — r/productivity, r/meetings, etc.)
- [ ] List on **Product Hunt**, **AlternativeTo**, **Hacker News**
- [ ] Set up **Google Analytics** or privacy-friendly alternative (Plausible, Umami) on the website
- [ ] Set up **email capture** for pre-launch interest / newsletter (ConvertKit, Buttondown, etc.)
- [ ] Prepare a **launch discount** or early-bird pricing if desired

## 10. Infrastructure & Ops

- [ ] Harden the **VPS** (firewall, fail2ban, SSH key-only, unattended upgrades)
- [ ] Set up **automated backups** for VPS
- [ ] Configure **uptime monitoring** (UptimeRobot, BetterStack — free tiers available)
- [ ] Set up a **CI/CD pipeline** for building & publishing new releases (GitHub Actions)
- [ ] Plan for **download hosting** — serve installer from VPS, GitHub Releases, or a CDN

## 11. Pre-Launch Testing

- [ ] Full end-to-end test on a **clean Windows 10 machine** (no dev tools installed)
- [ ] Full end-to-end test on a **clean Windows 11 machine**
- [ ] Test with **no GPU** (CPU-only transcription path)
- [ ] Test with various meeting apps (Zoom, Teams, Meet, Discord)
- [ ] Test the **purchase flow** with Stripe/Paddle test mode
- [ ] Test the **installer** with and without admin rights
- [ ] Verify **uninstaller** works cleanly

---

## Priority Order (Suggested)

| Phase | Items | Timeline |
|-------|-------|----------|
| **Phase 1 — Foundation** | Legal entity, payment provider, code signing, licensing | Weeks 1–2 |
| **Phase 2 — Product** | Installer polish, onboarding UX, API key decision, bundled FFmpeg | Weeks 2–3 |
| **Phase 3 — Website** | Landing page, docs, legal pages, DNS/SSL | Weeks 3–4 |
| **Phase 4 — Testing** | Clean machine testing, purchase flow testing | Week 4 |
| **Phase 5 — Launch** | Marketing prep, demo video, Product Hunt, go live | Week 5 |

> [!IMPORTANT]
> **Code signing is the #1 blocker.** Without it, Windows SmartScreen will scare away most users. Budget ~£200–400/year for a standard code signing cert, or ~£350+/year for EV (instant SmartScreen trust).

> [!WARNING]
> **The BYOK (Bring Your Own Key) model for OpenRouter/HuggingFace is a significant UX friction point for paid software.** Consider whether paying customers should need to set up their own API keys, or if you should provide a managed API with usage included in the purchase price.

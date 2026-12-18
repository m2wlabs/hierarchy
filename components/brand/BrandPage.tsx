import Link from "next/link";
import Logo from "@/components/ui/Logo";
import WindowDragStrip from "@/components/shell/WindowDragStrip";
import ScrollArea from "@/components/ui/ScrollArea";
import { BRAND_INK_HEX, BRAND_SUN_HEX, SUPPORT_CHIPS } from "@/lib/brandPalette";

export default function BrandPage() {
  return (
    <div className="brand-page">
      <WindowDragStrip />
      <ScrollArea>
        <div className="brand-content">
          <header className="brand-header">
            <nav className="brand-nav" aria-label="Brand guidelines">
              <Link href="/" className="brand-wordmark" title="Back to Hierarchy">
                Hierarchy
              </Link>
              <span className="brand-nav__meta">BRAND GUIDELINES · V1</span>
            </nav>
            <div className="brand-hero">
              <Logo className="brand-hero__logo" title="Hierarchy mark" />
              <h1 className="brand-hero__title">Hierarchy</h1>
              <p className="brand-hero__tagline">The Agent Coordination Brain</p>
              <p className="brand-hero__lede">
                A local-first coordination layer for teams of AI agents. This is the identity
                system: two brand colours, the working palette derived from them, and the type that
                carries them.
              </p>
            </div>
          </header>

          <section className="brand-section" aria-labelledby="brand-color-title">
            <div className="brand-section__head">
              <span className="brand-kicker">01 · PALETTE</span>
              <h2 className="brand-section__title" id="brand-color-title">
                Color
              </h2>
              <p className="brand-section__lede">
                Two colours do the talking. Sun is the signal, ink is the ground. Everything else
                is derived to give them room: a paper base, a quiet neutral scale, and four signal
                colours held to the same temperature.
              </p>
            </div>

            <div className="brand-swatches">
              <div className="brand-swatch brand-swatch--sun">
                <span className="brand-swatch__name">Brand Sun</span>
                <span className="brand-swatch__hex">{BRAND_SUN_HEX}</span>
              </div>
              <div className="brand-swatch brand-swatch--ink">
                <span className="brand-swatch__name">Brand Ink</span>
                <span className="brand-swatch__hex">{BRAND_INK_HEX}</span>
              </div>
            </div>

            <div className="brand-chips">
              {SUPPORT_CHIPS.map((chip) => (
                <div
                  key={chip.name}
                  className={`brand-chip brand-chip--${chip.tone}${chip.bordered ? " brand-chip--bordered" : ""}`}
                >
                  <span className="brand-chip__name">{chip.name}</span>
                  <span className="brand-chip__hex">{chip.hex}</span>
                </div>
              ))}
            </div>
          </section>

          <section className="brand-section brand-section--type" aria-labelledby="brand-type-title">
            <div className="brand-section__head">
              <span className="brand-kicker">02 · TYPOGRAPHY</span>
              <h2 className="brand-section__title" id="brand-type-title">
                Type
              </h2>
              <p className="brand-section__lede">
                Work Sans carries the brand at every size, from the wordmark down to the evidence
                trail. Weight does the hierarchy work: semibold for statements, regular for
                reading, Roboto Mono for anything a machine wrote.
              </p>
            </div>

            <div className="brand-specimen">
              <p className="brand-specimen__aa">Aa</p>
              <div className="brand-rule" />
              <div className="brand-spec-row">
                <span className="brand-spec-row__label">DISPLAY · 64 / 1.05</span>
                <p className="brand-spec-row__sample brand-spec-row__sample--display">
                  Coordination
                </p>
              </div>
              <div className="brand-rule" />
              <div className="brand-spec-row">
                <span className="brand-spec-row__label">HEADING · 40</span>
                <p className="brand-spec-row__sample brand-spec-row__sample--h1">
                  The spec is the law
                </p>
              </div>
              <div className="brand-rule" />
              <div className="brand-spec-row">
                <span className="brand-spec-row__label">SUBHEAD · 28</span>
                <p className="brand-spec-row__sample brand-spec-row__sample--h2">
                  Evidence over claims
                </p>
              </div>
              <div className="brand-rule" />
              <div className="brand-spec-row brand-spec-row--center">
                <span className="brand-spec-row__label">BODY · 16 / 1.55</span>
                <p className="brand-spec-row__sample brand-spec-row__sample--body">
                  Agents plan, review and build in a strict chain of command.
                </p>
              </div>
              <div className="brand-rule" />
              <div className="brand-spec-row brand-spec-row--center">
                <span className="brand-spec-row__label">CAPTION · 12</span>
                <p className="brand-spec-row__sample brand-spec-row__sample--caption">
                  {BRAND_SUN_HEX} · {BRAND_INK_HEX} · Work Sans
                </p>
              </div>
            </div>
          </section>

          <section className="brand-section" aria-labelledby="brand-logo-title">
            <div className="brand-section__head">
              <span className="brand-kicker">03 · MARK</span>
              <h2 className="brand-section__title" id="brand-logo-title">
                Logo
              </h2>
              <p className="brand-section__lede">
                The mark is a hierarchy in miniature: one node branching into siblings, every
                level accountable to the one above. Keep it on sun or ink, never on a busy ground.
              </p>
            </div>

            <div className="brand-logo-tiles">
              <div className="brand-logo-tile brand-logo-tile--light">
                <Logo width={84} height={96} title="Hierarchy mark on sun" />
              </div>
              <div className="brand-logo-tile brand-logo-tile--dark">
                <Logo width={84} height={96} title="Hierarchy mark on ink" />
              </div>
            </div>
          </section>

          <section className="brand-manifesto" aria-label="The four tenets">
            <span className="brand-manifesto__kicker">THE FOUR TENETS</span>
            <div className="brand-manifesto__list">
              <p className="brand-manifesto__line">The spec is the law.</p>
              <p className="brand-manifesto__line">Agents are workers.</p>
              <p className="brand-manifesto__line">Intelligence compounds.</p>
              <p className="brand-manifesto__line brand-manifesto__line--last">
                The human is sovereign.
              </p>
            </div>
          </section>

          <footer className="brand-footer">
            <span className="brand-footer__text">Hierarchy · Brand Guidelines v1</span>
            <span className="brand-footer__text">Work Sans · {BRAND_SUN_HEX} · {BRAND_INK_HEX}</span>
          </footer>
        </div>
      </ScrollArea>
    </div>
  );
}

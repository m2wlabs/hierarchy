import Link from "next/link";
import Logo from "@/components/ui/Logo";
import WindowDragStrip from "@/components/shell/WindowDragStrip";
import ScrollArea from "@/components/ui/ScrollArea";

type BrandChip = {
  name: string;
  hex: string;
  background: string;
  nameColor: string;
  hexColor: string;
  bordered?: boolean;
};

const SUPPORT_CHIPS: BrandChip[] = [
  {
    name: "Paper",
    hex: "#F7F8F1",
    background: "var(--bg)",
    nameColor: "var(--ink)",
    hexColor: "var(--ink-muted)",
    bordered: true,
  },
  {
    name: "Surface",
    hex: "#FFFFFF",
    background: "var(--surface)",
    nameColor: "var(--ink)",
    hexColor: "var(--ink-muted)",
    bordered: true,
  },
  {
    name: "Ink Muted",
    hex: "#58645F",
    background: "var(--ink-muted)",
    nameColor: "var(--surface)",
    hexColor: "var(--surface)",
  },
  {
    name: "Border",
    hex: "#E0E3D7",
    background: "var(--border)",
    nameColor: "var(--ink)",
    hexColor: "var(--ink)",
  },
  {
    name: "Accent Deep",
    hex: "#E8EC6A",
    background: "var(--accent-deep)",
    nameColor: "var(--on-accent)",
    hexColor: "var(--on-accent)",
  },
  {
    name: "Accent Soft",
    hex: "#FBFCD8",
    background: "var(--accent-soft)",
    nameColor: "var(--ink)",
    hexColor: "var(--ink-muted)",
    bordered: true,
  },
  {
    name: "Success",
    hex: "#2F7D5C",
    background: "var(--success)",
    nameColor: "var(--surface)",
    hexColor: "var(--surface)",
  },
  {
    name: "Warning",
    hex: "#8A5A0F",
    background: "var(--warning)",
    nameColor: "var(--surface)",
    hexColor: "var(--surface)",
  },
  {
    name: "Danger",
    hex: "#BE4430",
    background: "var(--danger)",
    nameColor: "var(--surface)",
    hexColor: "var(--surface)",
  },
  {
    name: "Info",
    hex: "#2C6C8A",
    background: "var(--info)",
    nameColor: "var(--surface)",
    hexColor: "var(--surface)",
  },
];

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
                <span className="brand-swatch__hex">#FDFFA1</span>
              </div>
              <div className="brand-swatch brand-swatch--ink">
                <span className="brand-swatch__name">Brand Ink</span>
                <span className="brand-swatch__hex">#001010</span>
              </div>
            </div>

            <div className="brand-chips">
              {SUPPORT_CHIPS.map((chip) => (
                <div
                  key={chip.name}
                  className={`brand-chip${chip.bordered ? " brand-chip--bordered" : ""}`}
                  style={{ backgroundColor: chip.background }}
                >
                  <span className="brand-chip__name" style={{ color: chip.nameColor }}>
                    {chip.name}
                  </span>
                  <span className="brand-chip__hex" style={{ color: chip.hexColor }}>
                    {chip.hex}
                  </span>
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
                  #FDFFA1 · #001010 · Work Sans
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
            <span className="brand-footer__text">Work Sans · #FDFFA1 · #001010</span>
          </footer>
        </div>
      </ScrollArea>
    </div>
  );
}

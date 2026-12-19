import type { Metadata } from "next";
import localFont from "next/font/local";
import { Roboto_Mono } from "next/font/google";
import AppShell from "@/components/shell/AppShell";
import "./globals.css";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/scrollbar.css";
import "./styles/components.css";
import "./styles/layout.css";
import "./styles/workspace.css";
import "./styles/canvas.css";
import "./styles/browser.css";
import "./styles/settings.css";
import "./styles/brand.css";

const workSans = localFont({
  src: "../fonts/WorkSans-Variable.woff2",
  variable: "--font-work-sans",
  weight: "100 900",
  style: "normal",
  display: "swap",
  fallback: ["system-ui", "sans-serif"],
});

const robotoMono = Roboto_Mono({
  subsets: ["latin"],
  weight: ["400", "500", "600"],
  variable: "--font-roboto-mono",
  display: "swap",
  fallback: ["ui-monospace", "Consolas", "monospace"],
});

export const metadata: Metadata = {
  title: "Hierarchy",
  description: "The Agent Coordination Brain",
};

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html lang="en" className={`${workSans.variable} ${robotoMono.variable}`}>
      <body>
        <AppShell>{children}</AppShell>
      </body>
    </html>
  );
}

import type { Metadata, Viewport } from "next";
import { IBM_Plex_Sans } from "next/font/google";
import "./globals.css";

// Served from this site with the page; nothing is fetched from Google by the browser.
const ui = IBM_Plex_Sans({ subsets: ["latin"], weight: ["400", "500", "600"], variable: "--font-ui", display: "swap" });

// An iPad or iPhone zooms the whole page into any field it types in whose
// text is under 16 px, and Alidian's fields are 12 px: the panels were left
// zoomed in. At most scale 1 stops that; iOS still lets a reader pinch to zoom.
export const viewport: Viewport = { width: "device-width", initialScale: 1, maximumScale: 1 };

export const metadata: Metadata = {
  title: "Alidian",
  description: "Point-cloud workbench: view, measure, draw and label LiDAR scans in the browser.",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className={ui.variable}>
      <body>{children}</body>
    </html>
  );
}

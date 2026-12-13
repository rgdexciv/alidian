import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "Datum",
  description: "Point-cloud workbench: view, measure, draw and label LiDAR scans in the browser.",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <body>{children}</body>
    </html>
  );
}

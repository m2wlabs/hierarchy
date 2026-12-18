export type BrandChip = {
  name: string;
  hex: string;
  tone: string;
  bordered?: boolean;
};

export const BRAND_SUN_HEX = "#FDFFA1";
export const BRAND_INK_HEX = "#001010";

export const SUPPORT_CHIPS: BrandChip[] = [
  { name: "Paper", hex: "#F7F8F1", tone: "paper", bordered: true },
  { name: "Surface", hex: "#FFFFFF", tone: "surface", bordered: true },
  { name: "Ink Muted", hex: "#58645F", tone: "ink-muted" },
  { name: "Border", hex: "#E0E3D7", tone: "border" },
  { name: "Accent Deep", hex: "#E8EC6A", tone: "accent-deep" },
  { name: "Accent Soft", hex: "#FBFCD8", tone: "accent-soft", bordered: true },
  { name: "Success", hex: "#2F7D5C", tone: "success" },
  { name: "Warning", hex: "#8A5A0F", tone: "warning" },
  { name: "Danger", hex: "#BE4430", tone: "danger" },
  { name: "Info", hex: "#2C6C8A", tone: "info" },
];

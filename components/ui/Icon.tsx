"use client";

import type { Icon } from "@tabler/icons-react";
import {
  IconAdjustments,
  IconAlertTriangle,
  IconArchive,
  IconBell,
  IconBolt,
  IconBox,
  IconBrain,
  IconChartBar,
  IconCheck,
  IconChevronDown,
  IconChevronRight,
  IconChevronUp,
  IconCircle,
  IconCopy,
  IconDashboard,
  IconDots,
  IconDotsVertical,
  IconFileText,
  IconFolder,
  IconFolderFilled,
  IconHistory,
  IconInbox,
  IconInfoCircle,
  IconKey,
  IconKeyboard,
  IconListCheck,
  IconLock,
  IconMessageCircle,
  IconMessages,
  IconPalette,
  IconPin,
  IconPlus,
  IconRefresh,
  IconScale,
  IconSearch,
  IconSend,
  IconSettings,
  IconShieldCheck,
  IconShieldLock,
  IconSitemap,
  IconSparkles,
  IconStack2,
  IconTool,
  IconTrash,
  IconWebhook,
  IconX,
} from "@tabler/icons-react";
import { SidebarSimple } from "@phosphor-icons/react";

const ICONS = {
  adjustments: IconAdjustments,
  "alert-triangle": IconAlertTriangle,
  archive: IconArchive,
  bell: IconBell,
  bolt: IconBolt,
  box: IconBox,
  brain: IconBrain,
  "chart-bar": IconChartBar,
  check: IconCheck,
  "chevron-down": IconChevronDown,
  "chevron-right": IconChevronRight,
  "chevron-up": IconChevronUp,
  circle: IconCircle,
  copy: IconCopy,
  dashboard: IconDashboard,
  dots: IconDots,
  "dots-vertical": IconDotsVertical,
  "file-text": IconFileText,
  folder: IconFolder,
  "folder-filled": IconFolderFilled,
  history: IconHistory,
  inbox: IconInbox,
  "info-circle": IconInfoCircle,
  key: IconKey,
  keyboard: IconKeyboard,
  "list-check": IconListCheck,
  lock: IconLock,
  "message-circle": IconMessageCircle,
  messages: IconMessages,
  palette: IconPalette,
  pin: IconPin,
  plus: IconPlus,
  refresh: IconRefresh,
  scale: IconScale,
  search: IconSearch,
  send: IconSend,
  settings: IconSettings,
  "shield-check": IconShieldCheck,
  "shield-lock": IconShieldLock,
  sitemap: IconSitemap,
  sparkles: IconSparkles,
  "stack-2": IconStack2,
  trash: IconTrash,
  webhook: IconWebhook,
  wrench: IconTool,
  x: IconX,
} satisfies Record<string, Icon>;

export type TablerIconName = keyof typeof ICONS;

export function TablerIcon({
  name,
  size = 16,
  stroke = 1.8,
  className,
}: {
  name: TablerIconName;
  size?: number;
  stroke?: number;
  className?: string;
}) {
  const Component = ICONS[name] ?? IconCircle;
  return <Component size={size} stroke={stroke} className={className} aria-hidden="true" />;
}

export function SidebarSimpleGlyph({
  filled = false,
  size = 20,
  className,
}: {
  filled?: boolean;
  size?: number;
  className?: string;
}) {
  return (
    <SidebarSimple
      size={size}
      weight={filled ? "fill" : "regular"}
      className={className}
      aria-hidden="true"
    />
  );
}

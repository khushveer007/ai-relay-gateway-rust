import {
  Activity,
  BarChart3,
  Box,
  Database,
  GitBranch,
  HeartPulse,
  Key,
  KeyRound,
  ScrollText,
  Server,
  Settings,
  ShieldAlert,
} from 'lucide-react';

export type ViewId =
  | 'overview'
  | 'analytics'
  | 'logs'
  | 'health'
  | 'providers'
  | 'keys'
  | 'gateway-keys'
  | 'routes'
  | 'models'
  | 'rules'
  | 'settings'
  | 'backup';

type RouteItem = {
  id: ViewId;
  label: string;
  shortLabel: string;
  icon: React.ComponentType<{ className?: string }>;
};

type RouteGroup = { label: string; items: RouteItem[] };

export const NAV_GROUPS: RouteGroup[] = [
  {
    label: 'Monitoring',
    items: [
      { id: 'overview', label: 'Overview', shortLabel: 'Overview', icon: Activity },
      { id: 'analytics', label: 'Analytics & Cost', shortLabel: 'Cost', icon: BarChart3 },
      { id: 'logs', label: 'Live Logs', shortLabel: 'Logs', icon: ScrollText },
      { id: 'health', label: 'Provider Health', shortLabel: 'Health', icon: HeartPulse },
    ],
  },
  {
    label: 'Relay configuration',
    items: [
      { id: 'providers', label: 'Providers', shortLabel: 'Providers', icon: Server },
      { id: 'keys', label: 'API Keys', shortLabel: 'API Keys', icon: KeyRound },
      { id: 'gateway-keys', label: 'Gateway Keys', shortLabel: 'GW Keys', icon: Key },
      { id: 'routes', label: 'Routes', shortLabel: 'Routes', icon: GitBranch },
      { id: 'models', label: 'Models & Pricing', shortLabel: 'Pricing', icon: Box },
      { id: 'rules', label: 'Error Rules', shortLabel: 'Rules', icon: ShieldAlert },
    ],
  },
  {
    label: 'Administration',
    items: [
      { id: 'settings', label: 'Settings', shortLabel: 'Settings', icon: Settings },
      { id: 'backup', label: 'Backup & Restore', shortLabel: 'Backup', icon: Database },
    ],
  },
];

export const NAV_ITEMS = NAV_GROUPS.flatMap((group) => group.items);
export const MOBILE_BOTTOM_IDS: ViewId[] = ['overview', 'analytics', 'providers', 'logs'];

export function readHashView(hash = window.location.hash): ViewId {
  const clean = hash.replace(/^#\/?/, '') as ViewId;
  return NAV_ITEMS.some((item) => item.id === clean) ? clean : 'overview';
}

export function hashForView(view: ViewId) {
  return `#/${view}`;
}

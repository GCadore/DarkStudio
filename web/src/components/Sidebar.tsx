import React from 'react';
import {
  Bell,
  CheckSquare,
  Hash,
  Home,
  LayoutGrid,
  PlaySquare,
  Plus,
  RefreshCw,
  Search,
  SlidersHorizontal,
  Users,
} from 'lucide-react';
import type { ChannelOverview, JobRow, StageId } from '../types';
import { StageAvatar } from './StageAvatar';

export type NavSection = 'home' | 'portal' | 'review' | 'team' | 'settings' | 'channel';

interface SidebarProps {
  activeSection: NavSection;
  activeChannelSlug: string | null;
  channels: ChannelOverview[];
  jobs: JobRow[];
  sseStatus: 'connecting' | 'connected' | 'disconnected';
  isRefreshing: boolean;
  searchQuery: string;
  searchInputRef: React.RefObject<HTMLInputElement>;
  onSearchChange: (q: string) => void;
  onSelectSection: (section: NavSection) => void;
  onSelectChannel: (slug: string) => void;
  onOpenNewJob: () => void;
  onRefresh: () => void;
}

const PINNED_AGENTS: Array<{ stage: StageId | 'core'; label: string; target: NavSection }> = [
  { stage: 'core', label: 'Core', target: 'home' },
  { stage: 'script_and_risk', label: 'ROSA', target: 'review' },
  { stage: 'audio_master', label: 'SONY', target: 'team' },
  { stage: 'thumbs', label: 'KIARA', target: 'portal' },
];

export const Sidebar: React.FC<SidebarProps> = ({
  activeSection,
  activeChannelSlug,
  channels,
  jobs,
  sseStatus,
  isRefreshing,
  searchQuery,
  searchInputRef,
  onSearchChange,
  onSelectSection,
  onSelectChannel,
  onOpenNewJob,
  onRefresh,
}) => {
  const waitingCount = jobs.filter((j) => j.status === 'waiting_approval').length;
  const runningCount = jobs.filter((j) => j.status === 'running').length;

  const navItems: Array<{
    id: NavSection;
    label: string;
    icon: React.FC<{ className?: string }>;
    badge?: number;
  }> = [
    { id: 'home', label: 'Início', icon: Home },
    { id: 'portal', label: 'Portal', icon: CheckSquare },
    { id: 'review', label: 'Revisão', icon: PlaySquare, badge: waitingCount },
    { id: 'team', label: 'Equipe', icon: Users },
    { id: 'settings', label: 'Configurações', icon: SlidersHorizontal },
  ];

  return (
    <aside className="studio-panel w-full lg:w-[254px] shrink-0 flex flex-col justify-between p-3.5 select-none">
      <div className="space-y-4">
        {/* Top brand bar */}
        <div className="flex items-center justify-between px-1">
          <button
            type="button"
            onClick={() => onSelectSection('home')}
            className="flex items-center gap-2.5 group text-left"
          >
            <StageAvatar stage="core" size="sm" />
            <span className="text-[16px] font-bold tracking-tight text-studio-text group-hover:text-limecore transition-colors">
              DarkOps
            </span>
          </button>

          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={onRefresh}
              title="Atualizar estado"
              className="p-1.5 rounded-lg text-studio-muted hover:text-studio-text hover:bg-studio-elevated transition-colors"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${isRefreshing ? 'animate-spin text-limecore' : ''}`} />
            </button>
            <button
              type="button"
              onClick={() => onSelectSection('review')}
              title={`${waitingCount} checkpoint(s) aguardando aprovação`}
              className="relative p-1.5 rounded-lg text-studio-muted hover:text-studio-text hover:bg-studio-elevated transition-colors"
            >
              <Bell className="w-3.5 h-3.5" />
              {waitingCount > 0 && (
                <span className="absolute -top-0.5 -right-0.5 min-w-[16px] h-[16px] px-1 rounded-full bg-rose-500 text-white text-[9px] font-bold flex items-center justify-center">
                  {waitingCount}
                </span>
              )}
            </button>
          </div>
        </div>

        {/* Workspace identity */}
        <div className="flex items-center gap-2.5 px-1.5 py-1 rounded-xl hover:bg-studio-surface/70 transition-colors">
          <div className="relative w-8 h-8 rounded-full bg-studio-elevated border border-studio-border-strong flex items-center justify-center text-[11px] font-bold text-studio-text">
            DK
            <span
              className={`absolute -bottom-0.5 -right-0.5 w-2.5 h-2.5 rounded-full ring-2 ring-[#0f110f] ${
                sseStatus === 'connected'
                  ? 'bg-limecore'
                  : sseStatus === 'connecting'
                    ? 'bg-amber-400 animate-pulse'
                    : 'bg-rose-500'
              }`}
            />
          </div>
          <div className="min-w-0">
            <div className="text-[13px] font-semibold text-studio-text truncate leading-tight">
              Dark Studio
            </div>
            <div className="text-[11px] text-studio-muted truncate">
              {channels.length} {channels.length === 1 ? 'canal' : 'canais'} · 10 etapas
            </div>
          </div>
        </div>

        {/* Quick Search (Ctrl K) */}
        <div className="flex items-center gap-1.5">
          <div className="relative flex-1">
            <Search className="w-3.5 h-3.5 text-studio-subtle absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              ref={searchInputRef}
              type="text"
              value={searchQuery}
              onChange={(e) => onSearchChange(e.target.value)}
              placeholder="Ir para..."
              className="w-full pl-8 pr-12 py-1.5 rounded-xl bg-studio-surface border border-studio-border text-[12px] text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore/50 transition-colors"
            />
            <span className="absolute right-2 top-1/2 -translate-y-1/2 text-[10px] font-mono text-studio-subtle bg-studio-elevated border border-studio-border px-1.5 py-0.5 rounded">
              Ctrl K
            </span>
          </div>
          <button
            type="button"
            onClick={onOpenNewJob}
            title="Novo vídeo"
            className="p-2 rounded-xl bg-studio-surface border border-studio-border text-studio-muted hover:text-limecore hover:border-limecore/40 transition-colors"
          >
            <LayoutGrid className="w-3.5 h-3.5" />
          </button>
        </div>

        {/* Primary Nav */}
        <nav className="space-y-0.5">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeSection === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => onSelectSection(item.id)}
                className={`w-full flex items-center justify-between px-2.5 py-2 rounded-xl text-[13px] font-medium transition-colors ${
                  active
                    ? 'bg-studio-elevated text-studio-text border border-studio-border-strong'
                    : 'text-studio-muted hover:text-studio-text hover:bg-studio-surface/70 border border-transparent'
                }`}
              >
                <span className="flex items-center gap-2.5">
                  <Icon className={`w-4 h-4 ${active ? 'text-limecore' : 'text-studio-muted'}`} />
                  {item.label}
                </span>
                {typeof item.badge === 'number' && item.badge > 0 && (
                  <span className="min-w-[20px] h-5 px-1.5 rounded-full bg-studio-surface border border-studio-border-strong text-[11px] font-semibold text-studio-text flex items-center justify-center">
                    {item.badge}
                  </span>
                )}
              </button>
            );
          })}
        </nav>

        {/* Pinned Stage Avatars Row */}
        <div className="pt-2 border-t border-studio-border/80">
          <div className="grid grid-cols-4 gap-1.5 px-0.5">
            {PINNED_AGENTS.map((agent) => (
              <button
                key={agent.stage}
                type="button"
                onClick={() => onSelectSection(agent.target)}
                className="flex flex-col items-center gap-1 py-1 rounded-xl hover:bg-studio-surface transition-colors group"
              >
                <StageAvatar
                  stage={agent.stage}
                  size="md"
                  status={
                    agent.stage === 'core'
                      ? 'online'
                      : agent.stage === 'script_and_risk' && waitingCount > 0
                        ? 'waiting'
                        : runningCount > 0
                          ? 'running'
                          : 'online'
                  }
                  badgeCount={agent.stage === 'script_and_risk' ? waitingCount : undefined}
                />
                <span className="text-[10px] font-medium text-studio-muted group-hover:text-studio-text truncate max-w-full">
                  {agent.label}
                </span>
              </button>
            ))}
          </div>
        </div>

        {/* Canais (Grupos) */}
        <div className="space-y-1.5 pt-1">
          <div className="flex items-center justify-between px-2">
            <span className="text-[11px] font-semibold text-studio-subtle tracking-wide">
              Canais
            </span>
            <button
              type="button"
              onClick={onOpenNewJob}
              title="Novo job"
              className="p-0.5 rounded text-studio-subtle hover:text-limecore transition-colors"
            >
              <Plus className="w-3.5 h-3.5" />
            </button>
          </div>

          <div className="space-y-1">
            {channels.length === 0 ? (
              <div className="px-2.5 py-2 text-[11px] text-studio-subtle">
                Nenhum canal encontrado
              </div>
            ) : (
              channels.map((ch) => {
                const isChannelActive =
                  activeSection === 'channel' && activeChannelSlug === ch.slug;
                const chWaiting = jobs.filter(
                  (j) => j.channel_slug === ch.slug && j.status === 'waiting_approval',
                ).length;

                return (
                  <button
                    key={ch.slug}
                    type="button"
                    onClick={() => onSelectChannel(ch.slug)}
                    className={`w-full flex items-center justify-between px-2.5 py-2 rounded-xl text-[13px] transition-all ${
                      isChannelActive
                        ? 'bg-limecore/[0.08] text-studio-text border border-limecore/45 font-semibold'
                        : 'text-studio-muted hover:text-studio-text hover:bg-studio-surface/70 border border-transparent font-medium'
                    }`}
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <Hash
                        className={`w-3.5 h-3.5 shrink-0 ${
                          isChannelActive ? 'text-limecore' : 'text-studio-subtle'
                        }`}
                      />
                      <span className="truncate">{ch.name}</span>
                    </span>
                    {chWaiting > 0 && (
                      <span className="min-w-[18px] h-[18px] px-1 rounded-full bg-studio-elevated border border-studio-border-strong text-[10px] font-semibold text-amber-300 flex items-center justify-center">
                        {chWaiting}
                      </span>
                    )}
                  </button>
                );
              })
            )}
          </div>
        </div>
      </div>

      {/* Bottom Live Engine Status */}
      <div className="pt-3 mt-4 border-t border-studio-border/80 space-y-2">
        <div className="flex items-center justify-between px-1.5 text-[11px]">
          <span className="text-studio-subtle font-medium">Motor DAG</span>
          <span className="text-limecore font-semibold">
            {runningCount > 0 ? `${runningCount} rodando` : 'Pronto'}
          </span>
        </div>

        <button
          type="button"
          onClick={() => onSelectSection('team')}
          className="w-full flex items-center gap-2.5 px-2 py-1.5 rounded-xl bg-studio-surface/80 border border-studio-border hover:border-studio-border-strong transition-colors text-left"
        >
          <StageAvatar
            stage={runningCount > 0 ? 'final_render' : 'core'}
            size="sm"
            status={runningCount > 0 ? 'running' : 'online'}
          />
          <div className="min-w-0 flex-1">
            <div className="text-[12px] font-semibold text-studio-text truncate">
              {runningCount > 0 ? 'JUNIN · Render/DAG' : 'DarkOps Engine'}
            </div>
            <div className="text-[10px] text-studio-muted truncate">
              {sseStatus === 'connected' ? 'SSE em tempo real ativo' : 'Reconectando SSE...'}
            </div>
          </div>
        </button>

        <div className="flex items-center gap-2 px-1.5 text-[11px] text-studio-muted">
          <span
            className={`w-2 h-2 rounded-full ${
              sseStatus === 'connected' ? 'bg-limecore' : 'bg-amber-400 animate-pulse'
            }`}
          />
          <span>
            {runningCount > 0
              ? `${runningCount} em execução`
              : waitingCount > 0
                ? `${waitingCount} aguardando ok`
                : 'Tudo em dia'}
          </span>
        </div>
      </div>
    </aside>
  );
};

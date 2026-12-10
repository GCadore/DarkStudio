import { useMemo, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  ArrowUpRight,
  Check,
  CheckCircle2,
  Clock,
  DollarSign,
  FolderOpen,
  Layers,
  Loader2,
  Play,
  Plus,
  ShieldAlert,
  Wallet,
} from 'lucide-react';
import { formatRelativeTime, formatUsd } from '../api';
import { STAGE_LABELS } from '../types';
import type { ChannelOverview, JobRow, StageId } from '../types';
import { StageAvatar, getStageAgent } from './StageAvatar';

export interface PortalKanbanViewProps {
  channels: ChannelOverview[];
  selectedChannel: string | null;
  jobs: JobRow[];
  activeStageByJob: Record<string, string>;
  onSelectChannel: (slug: string | null) => void;
  onOpenReview: (jobId: string) => void;
  onOpenNewJob: () => void;
  onOpenAddPitfall: () => void;
  onRunJob: (jobId: string) => Promise<void>;
}

type PortalSubTab = 'board' | 'published' | 'budget';

interface KanbanColumnDef {
  id: 'queued' | 'running' | 'waiting_approval' | 'attention';
  title: string;
  emptyText: string;
  accentClass: string;
  icon: typeof Clock;
  match: (status: string) => boolean;
}

const KANBAN_COLUMNS: KanbanColumnDef[] = [
  {
    id: 'queued',
    title: 'A produzir',
    emptyText: 'Nenhum vídeo na fila',
    accentClass: 'text-studio-muted',
    icon: Clock,
    match: (status) => status === 'queued',
  },
  {
    id: 'running',
    title: 'Em produção',
    emptyText: 'Nenhuma etapa ativa',
    accentClass: 'text-limecore',
    icon: Activity,
    match: (status) => status === 'running',
  },
  {
    id: 'waiting_approval',
    title: 'Para aprovação',
    emptyText: 'Sem checkpoints pendentes',
    accentClass: 'text-amber-400',
    icon: CheckCircle2,
    match: (status) => status === 'waiting_approval',
  },
  {
    id: 'attention',
    title: 'Em ajuste',
    emptyText: 'Nenhuma falha ou descarte',
    accentClass: 'text-rose-400',
    icon: AlertTriangle,
    match: (status) => status === 'failed' || status === 'discarded',
  },
];

function getStageLabel(stage: string | undefined): string {
  if (!stage) return 'Orquestrador';
  const info = STAGE_LABELS[stage as StageId];
  return info ? `${info.code} · ${info.label}` : stage;
}

function getAvatarStatus(
  jobStatus: string,
): 'online' | 'running' | 'waiting' | 'failed' | 'none' {
  if (jobStatus === 'running') return 'running';
  if (jobStatus === 'waiting_approval') return 'waiting';
  if (jobStatus === 'failed') return 'failed';
  if (jobStatus === 'queued') return 'online';
  return 'none';
}

export function PortalKanbanView({
  channels,
  selectedChannel,
  jobs,
  activeStageByJob,
  onSelectChannel,
  onOpenReview,
  onOpenNewJob,
  onOpenAddPitfall,
  onRunJob,
}: PortalKanbanViewProps) {
  const [activeTab, setActiveTab] = useState<PortalSubTab>('board');
  const [startingJobs, setStartingJobs] = useState<Record<string, boolean>>({});

  const channelBySlug = useMemo(() => {
    const map: Record<string, ChannelOverview> = {};
    for (const ch of channels) {
      map[ch.slug] = ch;
    }
    return map;
  }, [channels]);

  const selectedChannelObj = selectedChannel ? channelBySlug[selectedChannel] ?? null : null;

  const filteredJobs = useMemo(() => {
    if (!selectedChannel) return jobs;
    return jobs.filter((job) => job.channel_slug === selectedChannel);
  }, [jobs, selectedChannel]);

  const openJobs = useMemo(
    () =>
      filteredJobs.filter(
        (job) => job.status !== 'completed' && job.status !== 'discarded',
      ),
    [filteredJobs],
  );

  const completedJobs = useMemo(
    () => filteredJobs.filter((job) => job.status === 'completed'),
    [filteredJobs],
  );

  const budgetSummary = useMemo(() => {
    const targetChannels = selectedChannelObj ? [selectedChannelObj] : channels;
    const spent = targetChannels.reduce((acc, ch) => acc + (ch.daily_spent_usd || 0), 0);
    const budget = targetChannels.reduce((acc, ch) => acc + (ch.daily_budget_usd || 0), 0);
    const monidWallet = targetChannels.reduce(
      (acc, ch) => acc + (ch.monid_wallet_usd ?? 0),
      0,
    );
    const hasMonid = targetChannels.some((ch) => ch.monid_wallet_usd !== null);
    const ratio = budget > 0 ? spent / budget : 0;
    return { spent, budget, monidWallet, hasMonid, ratio };
  }, [channels, selectedChannelObj]);

  const handleRunJob = async (jobId: string) => {
    setStartingJobs((prev) => ({ ...prev, [jobId]: true }));
    try {
      await onRunJob(jobId);
    } finally {
      setStartingJobs((prev) => ({ ...prev, [jobId]: false }));
    }
  };

  const budgetDotColor =
    budgetSummary.ratio >= 0.9
      ? 'bg-rose-500'
      : budgetSummary.ratio >= 0.7
        ? 'bg-amber-400'
        : 'bg-limecore';

  return (
    <div className="flex flex-col h-full min-h-0 bg-studio-panel text-studio-text">
      {/* Header Row */}
      <div className="px-6 pt-5 pb-4 border-b border-studio-border flex flex-col gap-4 shrink-0">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-baseline gap-3 min-w-0">
            <h1 className="text-xl font-bold tracking-tight text-studio-text truncate">
              {selectedChannelObj?.name ?? 'Todos os Canais'}
            </h1>
            <span className="text-xs font-medium text-studio-muted">
              {openJobs.length} em aberto
            </span>
          </div>

          <div className="flex flex-wrap items-center gap-2.5">
            <div
              className="inline-flex items-center gap-2 rounded-full bg-[#151815] border border-studio-border px-3 py-1.5 text-xs font-mono text-studio-text"
              title="Gasto diário acumulado vs orçamento diário"
            >
              <span className={`w-2 h-2 rounded-full ${budgetDotColor}`} />
              <span>
                {formatUsd(budgetSummary.spent)}{' '}
                <span className="text-studio-subtle">/</span>{' '}
                <span className="text-studio-muted">{formatUsd(budgetSummary.budget)}</span>
              </span>
            </div>

            <button
              type="button"
              onClick={onOpenAddPitfall}
              className="inline-flex items-center gap-1.5 rounded-full bg-[#161916] hover:bg-studio-elevated border border-studio-border px-3.5 py-2 text-xs font-medium text-studio-text transition-colors"
            >
              <ShieldAlert className="w-3.5 h-3.5 text-amber-400" />
              Adicionar pitfall
            </button>

            <button
              type="button"
              onClick={onOpenNewJob}
              className="inline-flex items-center gap-1.5 bg-limecore hover:bg-limecore-bright text-[#0b0f06] font-bold text-xs rounded-full px-4 py-2 shadow-lime transition-colors"
            >
              <Plus className="w-4 h-4 stroke-[2.5]" />
              Novo vídeo
            </button>
          </div>
        </div>

        {/* Channel Filter Pills + Sub-tabs Row */}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onClick={() => onSelectChannel(null)}
              className={`rounded-full px-3 py-1 text-xs font-medium transition-colors border ${
                selectedChannel === null
                  ? 'bg-limecore/15 border-limecore/40 text-limecore'
                  : 'bg-[#151815] border-studio-border text-studio-muted hover:text-studio-text hover:bg-studio-elevated'
              }`}
            >
              Todos
            </button>
            {channels.map((ch) => {
              const active = selectedChannel === ch.slug;
              return (
                <button
                  key={ch.slug}
                  type="button"
                  onClick={() => onSelectChannel(ch.slug)}
                  className={`rounded-full px-3 py-1 text-xs font-medium transition-colors border inline-flex items-center gap-1.5 ${
                    active
                      ? 'bg-limecore/15 border-limecore/40 text-limecore'
                      : 'bg-[#151815] border-studio-border text-studio-muted hover:text-studio-text hover:bg-studio-elevated'
                  }`}
                >
                  <span
                    className={`w-1.5 h-1.5 rounded-full ${
                      ch.active ? 'bg-limecore' : 'bg-studio-subtle'
                    }`}
                  />
                  {ch.name}
                </button>
              );
            })}
          </div>

          {/* Sub-tabs */}
          <div className="inline-flex items-center gap-1 rounded-full bg-[#151815] border border-studio-border p-1">
            <button
              type="button"
              onClick={() => setActiveTab('board')}
              className={`rounded-full px-3.5 py-1 text-xs font-semibold transition-colors ${
                activeTab === 'board'
                  ? 'bg-[#202620] text-studio-text border border-studio-border-strong'
                  : 'text-studio-muted hover:text-studio-text border border-transparent'
              }`}
            >
              Quadro
            </button>
            <button
              type="button"
              onClick={() => setActiveTab('published')}
              className={`rounded-full px-3.5 py-1 text-xs font-semibold transition-colors inline-flex items-center gap-1.5 ${
                activeTab === 'published'
                  ? 'bg-[#202620] text-studio-text border border-studio-border-strong'
                  : 'text-studio-muted hover:text-studio-text border border-transparent'
              }`}
            >
              Publicados
              {completedJobs.length > 0 && (
                <span className="rounded-full bg-[#151815] px-1.5 py-0.2 text-[10px] font-mono text-limecore">
                  {completedJobs.length}
                </span>
              )}
            </button>
            <button
              type="button"
              onClick={() => setActiveTab('budget')}
              className={`rounded-full px-3.5 py-1 text-xs font-semibold transition-colors ${
                activeTab === 'budget'
                  ? 'bg-[#202620] text-studio-text border border-studio-border-strong'
                  : 'text-studio-muted hover:text-studio-text border border-transparent'
              }`}
            >
              Custos &amp; Budget
            </button>
          </div>
        </div>
      </div>

      {/* Main Content Area */}
      <div className="flex-1 min-h-0 overflow-y-auto p-5">
        {activeTab === 'board' && (
          <div className="bg-[#131613] border border-studio-border rounded-2xl p-3">
            <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-4 gap-3 items-start">
              {KANBAN_COLUMNS.map((col) => {
                const ColumnIcon = col.icon;
                const columnJobs = filteredJobs.filter((job) => col.match(job.status));

                return (
                  <section
                    key={col.id}
                    className="bg-[#0d0f0d] border border-studio-border rounded-2xl p-3 flex flex-col gap-3 min-h-[380px]"
                  >
                    <header className="flex items-center justify-between px-1 pt-0.5">
                      <div className="flex items-center gap-2 min-w-0">
                        <ColumnIcon className={`w-4 h-4 shrink-0 ${col.accentClass}`} />
                        <h2 className="text-xs font-semibold text-studio-text truncate">
                          {col.title}
                        </h2>
                      </div>
                      <span className="text-[11px] font-mono text-studio-muted bg-[#161916] border border-studio-border rounded-full px-2 py-0.5">
                        {columnJobs.length}
                      </span>
                    </header>

                    {columnJobs.length === 0 ? (
                      <div className="flex-1 flex flex-col items-center justify-center rounded-xl border border-dashed border-studio-border/80 px-4 py-10 text-center">
                        <Layers className="w-5 h-5 text-studio-subtle mb-2" />
                        <p className="text-xs text-studio-subtle">{col.emptyText}</p>
                      </div>
                    ) : (
                      <div className="flex flex-col gap-2.5">
                        {columnJobs.map((job) => {
                          const stage = activeStageByJob[job.id];
                          const agent = getStageAgent(stage ?? 'core');
                          const channelName =
                            channelBySlug[job.channel_slug]?.name ?? job.channel_slug;
                          const isStarting = Boolean(startingJobs[job.id]);

                          return (
                            <article
                              key={job.id}
                              className="bg-[#161a16] hover:bg-[#1b201b] border border-studio-border rounded-xl p-3.5 transition-colors space-y-3"
                            >
                              <div className="space-y-2">
                                <h3 className="text-sm font-semibold text-studio-text leading-snug break-words">
                                  {job.topic || 'Discovery (Ideation)'}
                                </h3>

                                <div className="flex flex-wrap items-center gap-1.5">
                                  <span className="bg-[#202520] text-studio-muted text-[11px] px-2 py-0.5 rounded-full">
                                    {channelName}
                                  </span>

                                  {stage && (
                                    <span className="bg-[#202520] text-studio-muted text-[11px] px-2 py-0.5 rounded-full">
                                      {getStageLabel(stage)}
                                    </span>
                                  )}

                                  {job.status === 'waiting_approval' && (
                                    <span className="bg-amber-500/15 border border-amber-500/30 text-amber-300 text-[11px] font-medium px-2 py-0.5 rounded-full">
                                      Aguardando ok
                                    </span>
                                  )}

                                  {job.status === 'failed' && (
                                    <span className="bg-rose-500/15 border border-rose-500/30 text-rose-300 text-[11px] font-medium px-2 py-0.5 rounded-full">
                                      Falha
                                    </span>
                                  )}

                                  {job.status === 'discarded' && (
                                    <span className="bg-[#202520] border border-studio-border-strong text-studio-subtle text-[11px] font-medium px-2 py-0.5 rounded-full">
                                      Descartado
                                    </span>
                                  )}
                                </div>
                              </div>

                              {/* Metadata Row */}
                              <div className="flex items-center justify-between gap-2 pt-0.5">
                                <div className="flex items-center gap-2 min-w-0">
                                  <StageAvatar
                                    stage={stage ?? 'core'}
                                    size="xs"
                                    status={getAvatarStatus(job.status)}
                                  />
                                  <span className="text-[11px] font-mono text-studio-muted truncate">
                                    {agent.codename}
                                  </span>
                                </div>

                                <div className="flex items-center gap-2.5 text-[11px] font-mono text-studio-muted shrink-0">
                                  <span className="text-studio-text">
                                    {formatUsd(job.total_cost_usd)}
                                  </span>
                                  <span className="text-studio-subtle">
                                    {formatRelativeTime(job.updated_at)}
                                  </span>
                                </div>
                              </div>

                              {/* Optional Discard Reason */}
                              {job.discard_reason && (
                                <div className="rounded-lg bg-[#111411] border border-studio-border px-2.5 py-2 text-[11px] text-studio-muted leading-relaxed">
                                  {job.discard_reason}
                                </div>
                              )}

                              {/* Bottom Action Button */}
                              {job.status === 'queued' ? (
                                <button
                                  type="button"
                                  disabled={isStarting}
                                  onClick={() => void handleRunJob(job.id)}
                                  className="w-full inline-flex items-center justify-center gap-1.5 rounded-lg bg-[#202520] hover:bg-limecore hover:text-[#0b0f06] border border-studio-border-strong hover:border-limecore px-3 py-2 text-xs font-semibold text-studio-text transition-colors disabled:opacity-50"
                                >
                                  {isStarting ? (
                                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                                  ) : (
                                    <Play className="w-3.5 h-3.5 fill-current" />
                                  )}
                                  {isStarting ? 'Iniciando...' : 'Iniciar produção'}
                                </button>
                              ) : job.status === 'waiting_approval' ? (
                                <button
                                  type="button"
                                  onClick={() => onOpenReview(job.id)}
                                  className="w-full inline-flex items-center justify-center gap-1.5 rounded-lg bg-limecore/10 hover:bg-limecore/20 border border-limecore/35 text-limecore px-3 py-2 text-xs font-semibold transition-colors"
                                >
                                  <Check className="w-3.5 h-3.5 stroke-[2.5]" />
                                  Revisar e aprovar
                                </button>
                              ) : (
                                <button
                                  type="button"
                                  onClick={() => onOpenReview(job.id)}
                                  className="w-full inline-flex items-center justify-center gap-1.5 rounded-lg bg-[#121512] hover:bg-[#222721] border border-studio-border px-3 py-2 text-xs font-medium text-studio-muted hover:text-studio-text transition-colors"
                                >
                                  Abrir na revisão
                                  <ArrowUpRight className="w-3.5 h-3.5" />
                                </button>
                              )}
                            </article>
                          );
                        })}
                      </div>
                    )}
                  </section>
                );
              })}
            </div>
          </div>
        )}

        {activeTab === 'published' && (
          <div className="space-y-3">
            {completedJobs.length === 0 ? (
              <div className="rounded-2xl bg-[#131613] border border-studio-border px-6 py-14 text-center flex flex-col items-center gap-2">
                <CheckCircle2 className="w-7 h-7 text-studio-subtle" />
                <p className="text-sm font-semibold text-studio-text">
                  Nenhum vídeo publicado ainda
                </p>
                <p className="text-xs text-studio-muted max-w-sm">
                  Assim que um job concluir todas as etapas do DAG e for entregue, ele
                  aparecerá aqui com acesso rápido aos artefatos.
                </p>
              </div>
            ) : (
              <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3">
                {completedJobs.map((job) => {
                  const channelName =
                    channelBySlug[job.channel_slug]?.name ?? job.channel_slug;
                  return (
                    <article
                      key={job.id}
                      className="bg-[#161a16] hover:bg-[#1b201b] border border-studio-border rounded-xl p-4 transition-colors flex flex-col justify-between gap-4"
                    >
                      <div className="space-y-2">
                        <div className="flex items-start justify-between gap-2">
                          <h3 className="text-sm font-semibold text-studio-text leading-snug">
                            {job.topic || job.id}
                          </h3>
                          <span className="shrink-0 rounded-full bg-limecore/15 border border-limecore/30 text-limecore text-[11px] font-medium px-2 py-0.5">
                            Concluído
                          </span>
                        </div>
                        <div className="flex flex-wrap items-center gap-2 text-xs text-studio-muted">
                          <span className="bg-[#202520] text-studio-muted text-[11px] px-2 py-0.5 rounded-full">
                            {channelName}
                          </span>
                          <span className="font-mono text-studio-text">
                            {formatUsd(job.total_cost_usd)}
                          </span>
                          <span className="text-studio-subtle">
                            {formatRelativeTime(job.updated_at)}
                          </span>
                        </div>
                      </div>

                      <button
                        type="button"
                        onClick={() => onOpenReview(job.id)}
                        className="w-full inline-flex items-center justify-center gap-1.5 rounded-lg bg-[#121512] hover:bg-[#222721] border border-studio-border px-3 py-2 text-xs font-medium text-studio-text transition-colors"
                      >
                        <FolderOpen className="w-3.5 h-3.5 text-limecore" />
                        Abrir artefatos
                      </button>
                    </article>
                  );
                })}
              </div>
            )}
          </div>
        )}

        {activeTab === 'budget' && (
          <div className="space-y-4">
            {/* Summary Cards */}
            <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
              <div className="rounded-2xl bg-[#151815] border border-studio-border p-4">
                <div className="flex items-center justify-between text-xs text-studio-muted mb-2">
                  <span>Gasto diário acumulado</span>
                  <DollarSign className="w-4 h-4 text-limecore" />
                </div>
                <div className="text-2xl font-bold font-mono text-studio-text">
                  {formatUsd(budgetSummary.spent)}
                </div>
                <p className="text-xs text-studio-subtle mt-1">
                  de {formatUsd(budgetSummary.budget)} disponíveis hoje
                </p>
              </div>

              <div className="rounded-2xl bg-[#151815] border border-studio-border p-4">
                <div className="flex items-center justify-between text-xs text-studio-muted mb-2">
                  <span>Utilização do orçamento</span>
                  <Activity className="w-4 h-4 text-studio-muted" />
                </div>
                <div className="text-2xl font-bold font-mono text-studio-text">
                  {Math.min(999, Math.round(budgetSummary.ratio * 100))}%
                </div>
                <div className="mt-2 h-1.5 w-full rounded-full bg-[#202520] overflow-hidden">
                  <div
                    className={`h-full rounded-full transition-all ${
                      budgetSummary.ratio >= 0.9
                        ? 'bg-rose-500'
                        : budgetSummary.ratio >= 0.7
                          ? 'bg-amber-400'
                          : 'bg-limecore'
                    }`}
                    style={{ width: `${Math.min(100, Math.round(budgetSummary.ratio * 100))}%` }}
                  />
                </div>
              </div>

              <div className="rounded-2xl bg-[#151815] border border-studio-border p-4">
                <div className="flex items-center justify-between text-xs text-studio-muted mb-2">
                  <span>Carteira Monid</span>
                  <Wallet className="w-4 h-4 text-limecore" />
                </div>
                <div className="text-2xl font-bold font-mono text-studio-text">
                  {budgetSummary.hasMonid ? formatUsd(budgetSummary.monidWallet) : '—'}
                </div>
                <p className="text-xs text-studio-subtle mt-1">
                  Saldo agregado nos canais filtrados
                </p>
              </div>
            </div>

            {/* Per-Channel Progress Cards */}
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {(selectedChannelObj ? [selectedChannelObj] : channels).map((ch) => {
                const pct =
                  ch.daily_budget_usd > 0
                    ? Math.min(100, (ch.daily_spent_usd / ch.daily_budget_usd) * 100)
                    : 0;
                const barColor =
                  pct >= 90 ? 'bg-rose-500' : pct >= 70 ? 'bg-amber-400' : 'bg-limecore';

                return (
                  <div
                    key={ch.slug}
                    className="rounded-2xl bg-[#161a16] border border-studio-border p-4 space-y-3"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div>
                        <h3 className="text-sm font-semibold text-studio-text">{ch.name}</h3>
                        <p className="text-xs font-mono text-studio-subtle">{ch.slug}</p>
                      </div>
                      <span
                        className={`rounded-full px-2.5 py-0.5 text-[11px] font-medium border ${
                          ch.active
                            ? 'bg-limecore/10 border-limecore/30 text-limecore'
                            : 'bg-[#202520] border-studio-border text-studio-subtle'
                        }`}
                      >
                        {ch.active ? 'Ativo' : 'Pausado'}
                      </span>
                    </div>

                    <div className="space-y-1.5">
                      <div className="flex items-center justify-between text-xs">
                        <span className="text-studio-muted">Orçamento diário</span>
                        <span className="font-mono text-studio-text">
                          {formatUsd(ch.daily_spent_usd)}{' '}
                          <span className="text-studio-subtle">/</span>{' '}
                          <span className="text-studio-muted">
                            {formatUsd(ch.daily_budget_usd)}
                          </span>
                        </span>
                      </div>
                      <div className="h-2 w-full rounded-full bg-[#0d0f0d] border border-studio-border overflow-hidden">
                        <div
                          className={`h-full rounded-full transition-all ${barColor}`}
                          style={{ width: `${pct}%` }}
                        />
                      </div>
                    </div>

                    <div className="grid grid-cols-3 gap-2 pt-1 text-xs">
                      <div className="rounded-lg bg-[#111411] border border-studio-border p-2.5">
                        <span className="block text-[10px] text-studio-subtle mb-0.5">
                          Teto / job
                        </span>
                        <span className="font-mono text-studio-text">
                          {formatUsd(ch.max_job_cost_usd)}
                        </span>
                      </div>
                      <div className="rounded-lg bg-[#111411] border border-studio-border p-2.5">
                        <span className="block text-[10px] text-studio-subtle mb-0.5">
                          Monid Wallet
                        </span>
                        <span className="font-mono text-studio-text">
                          {formatUsd(ch.monid_wallet_usd)}
                        </span>
                      </div>
                      <div className="rounded-lg bg-[#111411] border border-studio-border p-2.5">
                        <span className="block text-[10px] text-studio-subtle mb-0.5">
                          Motor visual
                        </span>
                        <span className="font-mono text-studio-text truncate block">
                          {ch.visual_engine ?? '—'}
                        </span>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

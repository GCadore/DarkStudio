import React, { useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  BookOpen,
  CheckCircle2,
  Compass,
  Cpu,
  Hash,
  LayoutGrid,
  Loader2,
  Send,
  ShieldCheck,
  Wallet,
} from 'lucide-react';
import { createJob, formatRelativeTime, formatUsd } from '../api';
import type { ChannelOverview, FeedEventItem, JobRow } from '../types';
import { StageAvatar } from './StageAvatar';

export interface HomeSummaryViewProps {
  channels: ChannelOverview[];
  jobs: JobRow[];
  events: FeedEventItem[];
  sseStatus: 'connecting' | 'connected' | 'disconnected';
  onSelectChannel: (slug: string) => void;
  onOpenReview: (jobId?: string) => void;
  onOpenPortal: () => void;
  onOpenNewJob: () => void;
  onOpenAddPitfall: () => void;
  onCreateDiscoveryJob: (channelSlug: string) => Promise<void>;
}

interface HomeChatTurn {
  id: string;
  userText: string;
  replyText: string;
  channelSlug?: string;
  createdJobId?: string;
  timestamp: string;
  error?: boolean;
}

export const HomeSummaryView: React.FC<HomeSummaryViewProps> = ({
  channels,
  jobs,
  events,
  sseStatus,
  onSelectChannel,
  onOpenReview,
  onOpenPortal,
  onOpenNewJob,
  onOpenAddPitfall,
  onCreateDiscoveryJob,
}) => {
  const [composerText, setComposerText] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [creatingDiscovery, setCreatingDiscovery] = useState(false);
  const [composerError, setComposerError] = useState<string | null>(null);
  const [turns, setTurns] = useState<HomeChatTurn[]>([]);

  const defaultChannel = useMemo(
    () => channels.find((c) => c.active) ?? channels[0] ?? null,
    [channels],
  );

  const waitingJobs = useMemo(
    () => jobs.filter((j) => j.status === 'waiting_approval'),
    [jobs],
  );

  const runningJobsCount = useMemo(
    () => jobs.filter((j) => j.status === 'running').length,
    [jobs],
  );

  const completedJobsCount = useMemo(
    () => jobs.filter((j) => j.status === 'completed').length,
    [jobs],
  );

  const channelSummaries = useMemo(() => {
    return channels.map((ch) => {
      const chJobs = jobs.filter((j) => j.channel_slug === ch.slug);
      const running = chJobs.filter((j) => j.status === 'running').length;
      const waiting = chJobs.filter((j) => j.status === 'waiting_approval').length;
      const completed = chJobs.filter((j) => j.status === 'completed').length;
      const queued = chJobs.filter((j) => j.status === 'queued').length;
      const budgetPct =
        ch.daily_budget_usd > 0
          ? Math.min(100, Math.round((ch.daily_spent_usd / ch.daily_budget_usd) * 100))
          : 0;

      return {
        channel: ch,
        running,
        waiting,
        completed,
        queued,
        budgetPct,
      };
    });
  }, [channels, jobs]);

  const totalDailySpent = useMemo(
    () => channels.reduce((acc, ch) => acc + (ch.daily_spent_usd || 0), 0),
    [channels],
  );

  const totalDailyBudget = useMemo(
    () => channels.reduce((acc, ch) => acc + (ch.daily_budget_usd || 0), 0),
    [channels],
  );

  const monidWalletUsd = useMemo(() => {
    const withWallet = channels.find(
      (ch) => ch.monid_wallet_usd !== null && ch.monid_wallet_usd !== undefined,
    );
    return withWallet?.monid_wallet_usd ?? null;
  }, [channels]);

  const activeEngineMode = useMemo(() => {
    const engines = Array.from(
      new Set(
        channels
          .filter((ch) => ch.active && ch.visual_engine)
          .map((ch) => ch.visual_engine as string),
      ),
    );
    if (engines.length > 0) return engines.join(' · ');
    return 'DAG padrão';
  }, [channels]);

  const latestEvent = events.length > 0 ? events[events.length - 1] : null;

  const handleDiscoveryClick = async () => {
    if (!defaultChannel) {
      onOpenNewJob();
      return;
    }
    if (creatingDiscovery) return;
    setCreatingDiscovery(true);
    setComposerError(null);
    try {
      await onCreateDiscoveryJob(defaultChannel.slug);
    } catch (err) {
      setComposerError(
        err instanceof Error ? err.message : 'Não foi possível criar job no modo descoberta.',
      );
    } finally {
      setCreatingDiscovery(false);
    }
  };

  const handleComposerSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = composerText.trim();
    if (submitting) return;

    setComposerError(null);

    if (!trimmed) {
      onOpenNewJob();
      return;
    }

    const lower = trimmed.toLowerCase();
    if (lower === '/portal') {
      setComposerText('');
      onOpenPortal();
      return;
    }
    if (lower === '/pitfall' || lower === '/pitfalls') {
      setComposerText('');
      onOpenAddPitfall();
      return;
    }
    if (lower === '/revisao' || lower === '/review' || lower === '/checkpoints') {
      setComposerText('');
      onOpenReview(waitingJobs[0]?.id);
      return;
    }
    if (lower === '/novo' || lower === '/new') {
      setComposerText('');
      onOpenNewJob();
      return;
    }

    if (!defaultChannel) {
      setComposerText('');
      onOpenNewJob();
      return;
    }

    setSubmitting(true);
    setComposerText('');
    const turnId = `turn-${Date.now()}`;

    try {
      const created = await createJob({
        channel_slug: defaultChannel.slug,
        topic: trimmed,
        auto_run: true,
      });

      setTurns((prev) => [
        ...prev,
        {
          id: turnId,
          userText: trimmed,
          replyText: `Job criado no canal #${defaultChannel.name} para "${created.topic}". O pipeline iniciou e vai pausar no primeiro checkpoint para sua aprovação.`,
          channelSlug: defaultChannel.slug,
          createdJobId: created.id,
          timestamp: new Date().toISOString(),
        },
      ]);
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Falha ao criar job';
      setComposerError(msg);
      setTurns((prev) => [
        ...prev,
        {
          id: turnId,
          userText: trimmed,
          replyText: `Não consegui iniciar o job em #${defaultChannel.name}: ${msg}`,
          timestamp: new Date().toISOString(),
          error: true,
        },
      ]);
    } finally {
      setSubmitting(false);
    }
  };

  const totalBudgetPct =
    totalDailyBudget > 0
      ? Math.min(100, Math.round((totalDailySpent / totalDailyBudget) * 100))
      : 0;

  return (
    <div className="flex h-full min-h-0 w-full studio-panel overflow-hidden">
      {/* Center Core Assistant / Briefing */}
      <div className="flex flex-1 flex-col min-w-0">
        {/* Top Header Pill Bar */}
        <div className="flex items-center justify-between gap-3 border-b border-studio-border px-5 py-3.5">
          <div className="studio-pill inline-flex min-w-0 items-center gap-2.5 px-3 py-1.5">
            <StageAvatar
              stage="core"
              size="sm"
              status={sseStatus === 'connected' ? 'online' : 'waiting'}
            />
            <span className="text-sm font-semibold text-studio-text">DarkOps Core</span>
            <span className="hidden sm:inline text-studio-subtle">·</span>
            <span className="hidden sm:inline truncate text-xs text-studio-muted">
              orquestrador DAG · age sob seus checkpoints
            </span>
          </div>

          <div className="hidden md:flex shrink-0 items-center gap-2 rounded-full border border-studio-border bg-studio-surface px-3 py-1 text-xs text-studio-muted">
            <span
              className={`h-2 w-2 rounded-full ${
                sseStatus === 'connected'
                  ? 'bg-limecore'
                  : sseStatus === 'connecting'
                    ? 'bg-amber-400 animate-pulse'
                    : 'bg-rose-500'
              }`}
            />
            <span>
              {sseStatus === 'connected'
                ? 'Stream conectado'
                : sseStatus === 'connecting'
                  ? 'Conectando...'
                  : 'Reconectando'}
            </span>
          </div>
        </div>

        {/* Scrollable Briefing Content */}
        <div className="flex-1 overflow-y-auto px-5 py-5 space-y-5">
          {/* Welcome & Quick Actions Card */}
          <div className="rounded-2xl border border-studio-border bg-studio-surface p-5">
            <div className="mb-4">
              <h1 className="text-base font-semibold text-studio-text">
                Central de Operações DarkOps
              </h1>
              <p className="mt-1 text-xs leading-relaxed text-studio-muted">
                Escolha uma ação rápida abaixo ou envie um tema no comando inferior. Nenhum vídeo
                avança ou publica sem passar pelos seus checkpoints.
              </p>
            </div>

            <div className="divide-y divide-studio-border rounded-xl border border-studio-border bg-[#121512]">
              <button
                type="button"
                onClick={handleDiscoveryClick}
                disabled={creatingDiscovery}
                className="flex w-full items-center justify-between gap-3 px-4 py-3 text-left transition hover:bg-studio-elevated first:rounded-t-xl disabled:opacity-60"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-limecore/30 bg-limecore/10 text-limecore">
                    {creatingDiscovery ? (
                      <Loader2 className="h-4 w-4 animate-spin" />
                    ) : (
                      <Compass className="h-4 w-4" />
                    )}
                  </div>
                  <div className="min-w-0">
                    <div className="truncate text-sm font-medium text-studio-text">
                      Criar vídeo no modo descoberta (Etapa 1)
                    </div>
                    <div className="truncate text-xs text-studio-muted">
                      {defaultChannel
                        ? `Dispara RADAR em #${defaultChannel.name} para sugerir pautas`
                        : 'Configure ou selecione um canal para começar'}
                    </div>
                  </div>
                </div>
                <ArrowRight className="h-4 w-4 shrink-0 text-studio-muted" />
              </button>

              <button
                type="button"
                onClick={() => onOpenReview(waitingJobs[0]?.id)}
                className="flex w-full items-center justify-between gap-3 px-4 py-3 text-left transition hover:bg-studio-elevated"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-amber-400/30 bg-amber-400/10 text-amber-300">
                    <CheckCircle2 className="h-4 w-4" />
                  </div>
                  <div className="min-w-0">
                    <div className="flex items-center gap-2 text-sm font-medium text-studio-text">
                      <span className="truncate">
                        Abrir checkpoints pendentes ({waitingJobs.length})
                      </span>
                      {waitingJobs.length > 0 && (
                        <span className="rounded-full bg-limecore px-2 py-0.5 text-[10px] font-bold text-[#0b0f06]">
                          ação
                        </span>
                      )}
                    </div>
                    <div className="truncate text-xs text-studio-muted">
                      Revisar roteiros, prévias de voz, thumbnails e entregas
                    </div>
                  </div>
                </div>
                <ArrowRight className="h-4 w-4 shrink-0 text-studio-muted" />
              </button>

              <button
                type="button"
                onClick={onOpenPortal}
                className="flex w-full items-center justify-between gap-3 px-4 py-3 text-left transition hover:bg-studio-elevated"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-studio-border bg-studio-surface text-studio-text">
                    <LayoutGrid className="h-4 w-4 text-studio-muted" />
                  </div>
                  <div className="min-w-0">
                    <div className="truncate text-sm font-medium text-studio-text">
                      Ver quadro de produção dos canais
                    </div>
                    <div className="truncate text-xs text-studio-muted">
                      Visão tabular de todos os jobs, estágios e custos
                    </div>
                  </div>
                </div>
                <ArrowRight className="h-4 w-4 shrink-0 text-studio-muted" />
              </button>

              <button
                type="button"
                onClick={onOpenAddPitfall}
                className="flex w-full items-center justify-between gap-3 px-4 py-3 text-left transition hover:bg-studio-elevated last:rounded-b-xl"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-studio-border bg-studio-surface text-studio-text">
                    <BookOpen className="h-4 w-4 text-studio-muted" />
                  </div>
                  <div className="min-w-0">
                    <div className="truncate text-sm font-medium text-studio-text">
                      Registrar aprendizado no pitfalls.md
                    </div>
                    <div className="truncate text-xs text-studio-muted">
                      Consolida regras editoriais e técnicas direto no contexto do canal
                    </div>
                  </div>
                </div>
                <ArrowRight className="h-4 w-4 shrink-0 text-studio-muted" />
              </button>
            </div>
          </div>

          {/* "Hoje" Divider */}
          <div className="flex items-center gap-3">
            <div className="h-px flex-1 bg-studio-border" />
            <span className="rounded-full border border-studio-border bg-studio-surface px-3 py-0.5 text-[11px] font-medium text-studio-muted">
              Hoje
            </span>
            <div className="h-px flex-1 bg-studio-border" />
          </div>

          {/* Operator Prompt Bubble */}
          <div className="flex justify-end">
            <div className="max-w-lg rounded-2xl rounded-tr-md border border-limecore-bubble-border bg-limecore-bubble px-4 py-2.5 text-sm text-studio-text">
              DarkOps, me passa o resumo do dia?
            </div>
          </div>

          {/* DarkOps Core Structured Daily Summary Bubble */}
          <div className="flex items-start gap-3">
            <StageAvatar
              stage="core"
              size="md"
              status={sseStatus === 'connected' ? 'online' : 'waiting'}
            />
            <div className="min-w-0 flex-1 max-w-2xl rounded-2xl rounded-tl-md border border-[#232822] bg-[#161916] p-4 space-y-3.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <span className="text-xs font-bold tracking-wide text-limecore">DARKOPS</span>
                  <span className="text-[11px] text-studio-subtle">
                    {latestEvent ? formatRelativeTime(latestEvent.event.timestamp) : 'agora'}
                  </span>
                </div>
                <div className="flex flex-wrap items-center gap-2 text-[11px] font-mono">
                  <span className="text-limecore">{runningJobsCount} rodando</span>
                  <span className="text-studio-subtle">·</span>
                  <span className="text-amber-300">{waitingJobs.length} aguardando</span>
                  <span className="text-studio-subtle">·</span>
                  <span className="text-studio-muted">{completedJobsCount} concluídos</span>
                </div>
              </div>

              <p className="text-[13.5px] leading-relaxed text-studio-text">
                Resumo consolidado dos seus canais ativos e do consumo real de hoje:
              </p>

              {channelSummaries.length === 0 ? (
                <div className="rounded-xl border border-studio-border bg-studio-surface px-4 py-3 text-xs text-studio-muted">
                  Nenhum canal carregado no momento.
                </div>
              ) : (
                <div className="space-y-2">
                  {channelSummaries.map(
                    ({ channel, running, waiting, completed, queued, budgetPct }) => (
                      <button
                        key={channel.slug}
                        type="button"
                        onClick={() => onSelectChannel(channel.slug)}
                        className="group flex w-full flex-col gap-2 rounded-xl border border-studio-border bg-studio-surface px-3.5 py-3 text-left transition hover:border-studio-border-strong hover:bg-studio-elevated"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <div className="flex min-w-0 items-center gap-1.5">
                            <Hash className="h-3.5 w-3.5 shrink-0 text-limecore" />
                            <span className="truncate text-sm font-semibold text-studio-text group-hover:text-limecore transition-colors">
                              {channel.name}
                            </span>
                            {channel.visual_engine && (
                              <span className="rounded-md border border-studio-border bg-[#111411] px-1.5 py-0.5 font-mono text-[10px] text-studio-muted">
                                {channel.visual_engine}
                              </span>
                            )}
                          </div>
                          <span className="font-mono text-xs text-studio-text">
                            {formatUsd(channel.daily_spent_usd)}{' '}
                            <span className="text-studio-subtle">
                              / {formatUsd(channel.daily_budget_usd)}
                            </span>
                          </span>
                        </div>

                        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                          <div className="flex flex-wrap items-center gap-2.5 text-[11px]">
                            <span className="text-limecore">{running} rodando</span>
                            <span className="text-amber-300">{waiting} aguardando aprovação</span>
                            <span className="text-studio-muted">{completed} concluídos</span>
                            {queued > 0 && (
                              <span className="text-studio-subtle">{queued} na fila</span>
                            )}
                          </div>

                          <div className="flex items-center gap-2">
                            <div className="h-1.5 w-16 overflow-hidden rounded-full bg-[#0f110f]">
                              <div
                                className={`h-full rounded-full ${
                                  budgetPct >= 90 ? 'bg-rose-500' : 'bg-limecore'
                                }`}
                                style={{ width: `${budgetPct}%` }}
                              />
                            </div>
                            <span className="font-mono text-[10px] text-studio-subtle">
                              {budgetPct}%
                            </span>
                          </div>
                        </div>
                      </button>
                    ),
                  )}
                </div>
              )}
            </div>
          </div>

          {/* Interactive Turns Created From Composer */}
          {turns.map((turn) => (
            <React.Fragment key={turn.id}>
              <div className="flex justify-end">
                <div className="max-w-lg rounded-2xl rounded-tr-md border border-limecore-bubble-border bg-limecore-bubble px-4 py-2.5 text-sm text-studio-text">
                  {turn.userText}
                </div>
              </div>
              <div className="flex items-start gap-3">
                <StageAvatar
                  stage="core"
                  size="md"
                  status={turn.error ? 'failed' : 'online'}
                />
                <div className="max-w-2xl rounded-2xl rounded-tl-md border border-[#232822] bg-[#161916] px-4 py-3 space-y-2">
                  <div className="flex items-center gap-2">
                    <span className="text-xs font-bold tracking-wide text-limecore">DARKOPS</span>
                    <span className="text-[11px] text-studio-subtle">
                      {formatRelativeTime(turn.timestamp)}
                    </span>
                  </div>
                  <p
                    className={`text-[13.5px] leading-relaxed ${
                      turn.error ? 'text-rose-300' : 'text-studio-text'
                    }`}
                  >
                    {turn.replyText}
                  </p>
                  {turn.channelSlug && (
                    <div className="flex flex-wrap items-center gap-2 pt-1">
                      <button
                        type="button"
                        onClick={() => onSelectChannel(turn.channelSlug!)}
                        className="inline-flex items-center gap-1.5 rounded-xl bg-limecore px-3 py-1.5 text-xs font-semibold text-[#0b0f06] transition hover:bg-limecore-bright"
                      >
                        Abrir #{turn.channelSlug}
                        <ArrowRight className="h-3.5 w-3.5" />
                      </button>
                      {turn.createdJobId && (
                        <button
                          type="button"
                          onClick={() => onOpenReview(turn.createdJobId)}
                          className="inline-flex items-center gap-1 rounded-xl border border-studio-border bg-studio-surface px-3 py-1.5 text-xs font-medium text-studio-text transition hover:bg-studio-elevated"
                        >
                          Ver job
                        </button>
                      )}
                    </div>
                  )}
                </div>
              </div>
            </React.Fragment>
          ))}
        </div>

        {/* Bottom Lime-Bordered Composer Bar */}
        <div className="border-t border-studio-border p-4">
          {composerError && (
            <div className="mb-2 flex items-center gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-1.5 text-xs text-rose-200">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-rose-400" />
              <span>{composerError}</span>
            </div>
          )}
          <form
            onSubmit={handleComposerSubmit}
            className="flex items-center gap-2.5 rounded-2xl border border-limecore/65 bg-[#131613] px-3.5 py-2 transition focus-within:border-limecore"
          >
            <input
              type="text"
              value={composerText}
              onChange={(e) => setComposerText(e.target.value)}
              placeholder="Mensagem · nada publica sem sua aprovação"
              className="w-full bg-transparent text-sm text-studio-text placeholder:text-studio-subtle focus:outline-none"
              disabled={submitting}
            />
            <button
              type="submit"
              disabled={submitting}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-xl bg-limecore px-3.5 py-2 text-xs font-semibold text-[#0b0f06] transition hover:bg-limecore-bright disabled:opacity-50"
            >
              {submitting ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Send className="h-3.5 w-3.5" />
              )}
              <span>{composerText.trim() ? 'Enviar' : 'Novo Job'}</span>
            </button>
          </form>
        </div>
      </div>

      {/* Right Core Inspector Rail */}
      <aside className="hidden xl:flex w-[250px] shrink-0 border-l border-studio-border flex-col p-5 gap-5 overflow-y-auto">
        <div className="flex flex-col items-center text-center pt-2">
          <StageAvatar
            stage="core"
            size="xl"
            status={sseStatus === 'connected' ? 'online' : 'waiting'}
          />
          <h2 className="mt-3 text-sm font-bold tracking-wider text-studio-text">DARKOPS</h2>
          <p className="mt-0.5 text-xs text-studio-muted">Motor DAG · Rust + SQLite WAL</p>
          <div className="mt-2.5 inline-flex items-center gap-1.5 rounded-full border border-studio-border bg-studio-surface px-2.5 py-1 text-xs font-medium">
            <span
              className={`h-2 w-2 rounded-full ${
                sseStatus === 'connected' ? 'bg-limecore' : 'bg-amber-400 animate-pulse'
              }`}
            />
            <span className={sseStatus === 'connected' ? 'text-limecore' : 'text-amber-300'}>
              {sseStatus === 'connected' ? 'Disponível' : 'Reconectando'}
            </span>
          </div>
        </div>

        {/* Como opera card */}
        <div className="rounded-2xl border border-studio-border bg-studio-surface p-4 space-y-3.5">
          <h3 className="text-xs font-semibold text-studio-text">Como opera</h3>

          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-[11px] text-studio-muted">
              <span>Gasto diário total</span>
              <span className="font-mono text-studio-text">{totalBudgetPct}%</span>
            </div>
            <div className="font-mono text-xs font-semibold text-studio-text">
              {formatUsd(totalDailySpent)}{' '}
              <span className="font-normal text-studio-subtle">
                / {formatUsd(totalDailyBudget)}
              </span>
            </div>
            <div className="h-1.5 w-full overflow-hidden rounded-full bg-[#0f110f]">
              <div
                className={`h-full rounded-full ${
                  totalBudgetPct >= 90 ? 'bg-rose-500' : 'bg-limecore'
                }`}
                style={{ width: `${totalBudgetPct}%` }}
              />
            </div>
          </div>

          {monidWalletUsd !== null && (
            <div className="flex items-center justify-between gap-2 border-t border-studio-border pt-3 text-xs">
              <span className="inline-flex items-center gap-1.5 text-studio-muted">
                <Wallet className="h-3.5 w-3.5 text-limecore" />
                Carteira Monid
              </span>
              <span className="font-mono font-semibold text-studio-text">
                {formatUsd(monidWalletUsd)}
              </span>
            </div>
          )}

          <div className="flex items-center justify-between gap-2 border-t border-studio-border pt-3 text-xs">
            <span className="inline-flex items-center gap-1.5 text-studio-muted">
              <ShieldCheck className="h-3.5 w-3.5 text-limecore" />
              Prompt Guard
            </span>
            <span className="font-mono text-[11px] text-limecore">cache-first</span>
          </div>

          <div className="flex items-center justify-between gap-2 border-t border-studio-border pt-3 text-xs">
            <span className="inline-flex items-center gap-1.5 text-studio-muted">
              <Cpu className="h-3.5 w-3.5 text-studio-muted" />
              Engine ativa
            </span>
            <span className="truncate font-mono text-[11px] text-studio-text">
              {activeEngineMode}
            </span>
          </div>
        </div>
      </aside>
    </div>
  );
};

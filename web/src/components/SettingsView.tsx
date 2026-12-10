import { useEffect, useState } from 'react';
import {
  CheckCircle2,
  Cpu,
  Database,
  Radio,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Wallet,
} from 'lucide-react';
import { addPitfall, formatUsd } from '../api';
import type { AddPitfallResponse, ChannelOverview } from '../types';

export interface SettingsViewProps {
  channels: ChannelOverview[];
  sseStatus: 'connecting' | 'connected' | 'disconnected';
  onOpenAddPitfall: () => void;
  onRefresh: () => void;
}

export function SettingsView({
  channels,
  sseStatus,
  onOpenAddPitfall,
  onRefresh,
}: SettingsViewProps) {
  const [selectedSlug, setSelectedSlug] = useState(channels[0]?.slug ?? '');
  const [feedback, setFeedback] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<AddPitfallResponse | null>(null);

  useEffect(() => {
    if (!selectedSlug && channels.length > 0) {
      setSelectedSlug(channels[0].slug);
    }
  }, [channels, selectedSlug]);

  const handlePitfallSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedSlug || !feedback.trim()) {
      setError('Selecione um canal e descreva o aprendizado observado.');
      return;
    }

    setSubmitting(true);
    setError(null);
    try {
      const resp = await addPitfall(selectedSlug, { feedback: feedback.trim() });
      setResult(resp);
      setFeedback('');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Erro ao consolidar pitfall');
    } finally {
      setSubmitting(false);
    }
  };

  const sseLabel =
    sseStatus === 'connected'
      ? 'Conectado'
      : sseStatus === 'connecting'
        ? 'Reconectando...'
        : 'Desconectado';

  const sseBadgeClass =
    sseStatus === 'connected'
      ? 'bg-limecore/15 border-limecore/35 text-limecore'
      : sseStatus === 'connecting'
        ? 'bg-amber-500/15 border-amber-500/35 text-amber-300'
        : 'bg-rose-500/15 border-rose-500/35 text-rose-300';

  const sseDotClass =
    sseStatus === 'connected'
      ? 'bg-limecore'
      : sseStatus === 'connecting'
        ? 'bg-amber-400 animate-pulse'
        : 'bg-rose-500';

  return (
    <div className="flex flex-col h-full min-h-0 bg-studio-panel text-studio-text">
      {/* Header */}
      <div className="px-6 pt-5 pb-4 border-b border-studio-border flex flex-wrap items-center justify-between gap-3 shrink-0">
        <div className="flex items-baseline gap-3">
          <h1 className="text-xl font-bold tracking-tight text-studio-text">Configurações</h1>
          <span className="text-xs text-studio-muted">
            {channels.length} {channels.length === 1 ? 'canal registrado' : 'canais registrados'}
          </span>
        </div>

        <div className="flex items-center gap-2.5">
          <button
            type="button"
            onClick={onOpenAddPitfall}
            className="inline-flex items-center gap-1.5 rounded-full bg-[#161916] hover:bg-studio-elevated border border-studio-border px-3.5 py-2 text-xs font-medium text-studio-text transition-colors"
          >
            <ShieldAlert className="w-3.5 h-3.5 text-amber-400" />
            Modal Pitfall
          </button>

          <button
            type="button"
            onClick={onRefresh}
            className="inline-flex items-center gap-1.5 rounded-full bg-limecore hover:bg-limecore-bright text-[#0b0f06] font-bold text-xs px-4 py-2 shadow-lime transition-colors"
          >
            <RefreshCw className="w-3.5 h-3.5 stroke-[2.5]" />
            Atualizar dados
          </button>
        </div>
      </div>

      {/* Scrollable Body */}
      <div className="flex-1 min-h-0 overflow-y-auto p-6 space-y-6">
        {/* Runtime & SSE Status */}
        <section className="grid grid-cols-1 md:grid-cols-3 gap-3">
          <div className="rounded-2xl bg-[#151815] border border-studio-border p-4 flex flex-col justify-between gap-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-medium text-studio-muted flex items-center gap-1.5">
                <Radio className="w-4 h-4 text-limecore" />
                Stream SSE em tempo real
              </span>
              <span
                className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[11px] font-semibold ${sseBadgeClass}`}
              >
                <span className={`w-1.5 h-1.5 rounded-full ${sseDotClass}`} />
                {sseLabel}
              </span>
            </div>
            <p className="text-xs font-mono text-studio-subtle">GET /api/events</p>
          </div>

          <div className="rounded-2xl bg-[#151815] border border-studio-border p-4 flex flex-col justify-between gap-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-medium text-studio-muted flex items-center gap-1.5">
                <Database className="w-4 h-4 text-studio-muted" />
                Persistência local
              </span>
              <span className="rounded-full bg-limecore/10 border border-limecore/30 text-limecore px-2.5 py-0.5 text-[11px] font-semibold">
                SQLite WAL
              </span>
            </div>
            <p className="text-xs text-studio-subtle">
              Estado do DAG, checkpoints e uso de tokens sincronizados em disco.
            </p>
          </div>

          <div className="rounded-2xl bg-[#151815] border border-studio-border p-4 flex flex-col justify-between gap-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-medium text-studio-muted flex items-center gap-1.5">
                <ShieldCheck className="w-4 h-4 text-limecore" />
                Token Guard
              </span>
              <span className="rounded-full bg-limecore/10 border border-limecore/30 text-limecore px-2.5 py-0.5 text-[11px] font-semibold">
                Ativo
              </span>
            </div>
            <p className="text-xs text-studio-subtle">
              Bloqueia execuções acima do orçamento diário ou teto de custo por job.
            </p>
          </div>
        </section>

        {/* Registered Channels */}
        <section className="rounded-2xl bg-[#151815] border border-studio-border overflow-hidden">
          <div className="px-5 py-4 border-b border-studio-border flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Cpu className="w-4 h-4 text-limecore" />
              <h2 className="text-sm font-semibold text-studio-text">
                Canais, Orçamentos e Carteiras
              </h2>
            </div>
            <span className="text-xs font-mono text-studio-subtle">channel.yaml</span>
          </div>

          {channels.length === 0 ? (
            <div className="p-8 text-center text-xs text-studio-muted">
              Nenhum canal registrado no servidor.
            </div>
          ) : (
            <div className="overflow-x-auto">
              <table className="w-full text-left border-collapse">
                <thead>
                  <tr className="border-b border-studio-border text-[11px] font-medium text-studio-muted bg-[#111411]">
                    <th className="py-3 px-5">Canal</th>
                    <th className="py-3 px-4">Config Path</th>
                    <th className="py-3 px-4">Motor Visual</th>
                    <th className="py-3 px-4">Gasto / Orçamento Diário</th>
                    <th className="py-3 px-4">Teto / Job</th>
                    <th className="py-3 px-5 text-right">Monid Wallet</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-studio-border text-xs">
                  {channels.map((ch) => {
                    const pct =
                      ch.daily_budget_usd > 0
                        ? Math.min(100, (ch.daily_spent_usd / ch.daily_budget_usd) * 100)
                        : 0;
                    return (
                      <tr
                        key={ch.slug}
                        className="hover:bg-[#191d19] transition-colors"
                      >
                        <td className="py-3.5 px-5">
                          <div className="flex items-center gap-2">
                            <span
                              className={`w-2 h-2 rounded-full shrink-0 ${
                                ch.active ? 'bg-limecore' : 'bg-studio-subtle'
                              }`}
                            />
                            <div>
                              <div className="font-semibold text-studio-text">{ch.name}</div>
                              <div className="font-mono text-[11px] text-studio-subtle">
                                {ch.slug}
                              </div>
                            </div>
                          </div>
                        </td>
                        <td className="py-3.5 px-4 font-mono text-[11px] text-studio-muted max-w-[240px] truncate">
                          {ch.config_path}
                        </td>
                        <td className="py-3.5 px-4">
                          <span className="inline-flex rounded-full bg-[#202520] border border-studio-border px-2.5 py-0.5 font-mono text-[11px] text-studio-text">
                            {ch.visual_engine ?? '—'}
                          </span>
                        </td>
                        <td className="py-3.5 px-4 min-w-[180px]">
                          <div className="flex items-center justify-between font-mono text-[11px] mb-1">
                            <span className="text-studio-text">
                              {formatUsd(ch.daily_spent_usd)}
                            </span>
                            <span className="text-studio-subtle">
                              {formatUsd(ch.daily_budget_usd)}
                            </span>
                          </div>
                          <div className="h-1.5 w-full rounded-full bg-[#0d0f0d] overflow-hidden">
                            <div
                              className={`h-full rounded-full ${
                                pct >= 90
                                  ? 'bg-rose-500'
                                  : pct >= 70
                                    ? 'bg-amber-400'
                                    : 'bg-limecore'
                              }`}
                              style={{ width: `${pct}%` }}
                            />
                          </div>
                        </td>
                        <td className="py-3.5 px-4 font-mono text-studio-text">
                          {formatUsd(ch.max_job_cost_usd)}
                        </td>
                        <td className="py-3.5 px-5 text-right font-mono text-studio-text">
                          <span className="inline-flex items-center justify-end gap-1.5">
                            <Wallet className="w-3.5 h-3.5 text-studio-subtle" />
                            {formatUsd(ch.monid_wallet_usd)}
                          </span>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </section>

        {/* Inline Pitfall Consolidation Manager */}
        <section className="rounded-2xl bg-[#151815] border border-studio-border overflow-hidden">
          <div className="px-5 py-4 border-b border-studio-border flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <ShieldAlert className="w-4 h-4 text-amber-400" />
              <h2 className="text-sm font-semibold text-studio-text">
                Consolidação de Pitfalls (skills/pitfalls.md)
              </h2>
            </div>
            <span className="rounded-full bg-[#202520] border border-studio-border px-2.5 py-0.5 text-[11px] font-mono text-studio-muted">
              {result ? `${result.total_rules} / 25 regras` : 'Teto rígido: 25 regras'}
            </span>
          </div>

          <form onSubmit={handlePitfallSubmit} className="p-5 space-y-4">
            {error && (
              <div className="rounded-xl bg-rose-500/15 border border-rose-500/35 px-3.5 py-2.5 text-xs text-rose-200">
                {error}
              </div>
            )}

            {result && (
              <div className="rounded-xl bg-limecore/10 border border-limecore/30 p-4 space-y-2 text-xs">
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-1.5 font-semibold text-limecore">
                    <CheckCircle2 className="w-4 h-4" />
                    Regra consolidada em {result.channel_slug}
                  </span>
                  <span className="font-mono font-semibold text-limecore">
                    {result.total_rules} / 25
                  </span>
                </div>
                <p className="text-studio-text font-mono text-[11px] bg-[#0f110f] border border-studio-border rounded-lg p-2.5">
                  {result.consolidated_rule}
                </p>
                <p className="text-[11px] font-mono text-studio-muted truncate">
                  {result.pitfalls_path}
                </p>
              </div>
            )}

            <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
              <div>
                <label className="block text-xs font-medium text-studio-muted mb-1.5">
                  Canal alvo
                </label>
                <select
                  value={selectedSlug}
                  onChange={(e) => setSelectedSlug(e.target.value)}
                  className="w-full rounded-xl bg-[#161916] border border-studio-border px-3 py-2.5 text-xs text-studio-text focus:outline-none focus:border-limecore"
                >
                  {channels.map((ch) => (
                    <option key={ch.slug} value={ch.slug}>
                      {ch.name} ({ch.slug})
                    </option>
                  ))}
                </select>
                <p className="mt-2 text-[11px] text-studio-subtle leading-relaxed">
                  O feedback é sintetizado em uma regra objetiva e persistido em{' '}
                  <code className="font-mono text-studio-muted">skills/pitfalls.md</code> para
                  guiar as próximas gerações.
                </p>
              </div>

              <div className="md:col-span-2">
                <label className="block text-xs font-medium text-studio-muted mb-1.5">
                  Feedback / Erro observado
                </label>
                <textarea
                  rows={4}
                  value={feedback}
                  onChange={(e) => setFeedback(e.target.value)}
                  placeholder="Ex: Evitar cortes bruscos na trilha sonora durante transições de cena e manter termos neutros nos primeiros 30s."
                  className="w-full rounded-xl bg-[#161916] border border-studio-border p-3 text-xs text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore"
                />
              </div>
            </div>

            <div className="flex items-center justify-end pt-1">
              <button
                type="submit"
                disabled={submitting || channels.length === 0}
                className="inline-flex items-center gap-2 rounded-full bg-limecore hover:bg-limecore-bright text-[#0b0f06] font-bold text-xs px-5 py-2.5 shadow-lime transition-colors disabled:opacity-50"
              >
                {submitting ? 'Consolidando...' : 'Consolidar regra'}
              </button>
            </div>
          </form>
        </section>
      </div>
    </div>
  );
}

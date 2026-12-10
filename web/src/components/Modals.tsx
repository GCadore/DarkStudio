import { useState } from 'react';
import { CheckCircle2, Plus, ShieldAlert, Sparkles, X } from 'lucide-react';
import { addPitfall, createJob } from '../api';
import type { AddPitfallResponse, ChannelOverview, JobRow } from '../types';

interface NewJobModalProps {
  channels: ChannelOverview[];
  defaultChannelSlug: string | null;
  onClose: () => void;
  onCreated: (job: JobRow) => void;
}

export function NewJobModal({
  channels,
  defaultChannelSlug,
  onClose,
  onCreated,
}: NewJobModalProps) {
  const [channelSlug, setChannelSlug] = useState(
    defaultChannelSlug ?? channels[0]?.slug ?? '',
  );
  const [discoveryMode, setDiscoveryMode] = useState(false);
  const [topic, setTopic] = useState('');
  const [sourceUrl, setSourceUrl] = useState('');
  const [autoRun, setAutoRun] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!channelSlug) {
      setError('Selecione um canal.');
      return;
    }
    if (!discoveryMode && !topic.trim()) {
      setError('Informe um tópico ou ative o Modo Descoberta (Ideation).');
      return;
    }

    setSubmitting(true);
    setError(null);
    try {
      const job = await createJob({
        channel_slug: channelSlug,
        topic: discoveryMode ? null : topic.trim(),
        source_url: sourceUrl.trim() || null,
        auto_run: autoRun,
      });
      onCreated(job);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Erro ao criar job');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-sm p-4">
      <div className="w-full max-w-md rounded-[22px] bg-[#0f110f] border border-studio-border shadow-panel overflow-hidden">
        <div className="px-5 py-4 border-b border-studio-border flex items-center justify-between">
          <div className="flex items-center gap-2">
            <span className="w-6 h-6 rounded-lg bg-limecore/15 border border-limecore/30 flex items-center justify-center">
              <Plus className="w-3.5 h-3.5 text-limecore" />
            </span>
            <h3 className="text-sm font-semibold text-studio-text">Novo Vídeo de Produção</h3>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-lg hover:bg-studio-elevated text-studio-muted hover:text-studio-text transition-colors"
            aria-label="Fechar"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="p-5 space-y-4">
          {error && (
            <div className="rounded-xl bg-rose-500/15 border border-rose-500/35 px-3.5 py-2.5 text-xs text-rose-200">
              {error}
            </div>
          )}

          <div>
            <label className="block text-xs font-medium text-studio-muted mb-1.5">Canal</label>
            <select
              value={channelSlug}
              onChange={(e) => setChannelSlug(e.target.value)}
              className="w-full rounded-xl bg-[#161916] border border-studio-border px-3 py-2.5 text-xs text-studio-text focus:outline-none focus:border-limecore"
            >
              {channels.map((ch) => (
                <option key={ch.slug} value={ch.slug}>
                  {ch.name} ({ch.slug})
                </option>
              ))}
            </select>
          </div>

          <div className="flex items-center gap-1.5 p-1 rounded-xl bg-[#161916] border border-studio-border">
            <button
              type="button"
              onClick={() => setDiscoveryMode(false)}
              className={`flex-1 py-2 rounded-lg text-xs font-semibold transition-colors ${
                !discoveryMode
                  ? 'bg-limecore text-[#0b0f06]'
                  : 'text-studio-muted hover:text-studio-text'
              }`}
            >
              Tópico Direto
            </button>
            <button
              type="button"
              onClick={() => setDiscoveryMode(true)}
              className={`flex-1 py-2 rounded-lg text-xs font-semibold inline-flex items-center justify-center gap-1.5 transition-colors ${
                discoveryMode
                  ? 'bg-amber-400 text-[#0b0f06]'
                  : 'text-studio-muted hover:text-studio-text'
              }`}
            >
              <Sparkles className="w-3.5 h-3.5" />
              Discovery (Ideation)
            </button>
          </div>

          {!discoveryMode ? (
            <div>
              <label className="block text-xs font-medium text-studio-muted mb-1.5">
                Tópico do vídeo
              </label>
              <input
                type="text"
                value={topic}
                onChange={(e) => setTopic(e.target.value)}
                placeholder="Ex: SCP-173 — A Escultura"
                className="w-full rounded-xl bg-[#161916] border border-studio-border px-3 py-2.5 text-xs text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore"
              />
            </div>
          ) : (
            <div className="rounded-xl bg-amber-500/10 border border-amber-500/30 p-3.5 text-xs text-amber-200/90 leading-relaxed">
              O pipeline iniciará pela etapa <strong>1. Market &amp; Ideas</strong> usando Monid +
              Oráculo para propor temas inéditos e pausar no checkpoint humano.
            </div>
          )}

          <div>
            <label className="block text-xs font-medium text-studio-muted mb-1.5">
              URL da Fonte (opcional)
            </label>
            <input
              type="url"
              value={sourceUrl}
              onChange={(e) => setSourceUrl(e.target.value)}
              placeholder="https://scp-wiki.wikidot.com/scp-173"
              className="w-full rounded-xl bg-[#161916] border border-studio-border px-3 py-2.5 text-xs text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore"
            />
          </div>

          <label className="inline-flex items-center gap-2.5 text-xs text-studio-muted hover:text-studio-text cursor-pointer select-none">
            <input
              type="checkbox"
              checked={autoRun}
              onChange={(e) => setAutoRun(e.target.checked)}
              className="rounded bg-[#161916] border-studio-border accent-limecore"
            />
            Iniciar execução do DAG automaticamente
          </label>

          <div className="flex items-center justify-end gap-2.5 pt-3 border-t border-studio-border">
            <button
              type="button"
              onClick={onClose}
              className="px-4 py-2 rounded-full bg-[#161916] hover:bg-studio-elevated border border-studio-border text-xs font-medium text-studio-muted hover:text-studio-text transition-colors"
            >
              Cancelar
            </button>
            <button
              type="submit"
              disabled={submitting}
              className="px-5 py-2 rounded-full bg-limecore hover:bg-limecore-bright text-xs font-bold text-[#0b0f06] shadow-lime transition-colors disabled:opacity-50"
            >
              {submitting ? 'Criando...' : 'Criar Vídeo'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}

interface AddPitfallModalProps {
  channels: ChannelOverview[];
  defaultChannelSlug: string | null;
  onClose: () => void;
}

export function AddPitfallModal({
  channels,
  defaultChannelSlug,
  onClose,
}: AddPitfallModalProps) {
  const [channelSlug, setChannelSlug] = useState(
    defaultChannelSlug ?? channels[0]?.slug ?? '',
  );
  const [feedback, setFeedback] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<AddPitfallResponse | null>(null);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!channelSlug || !feedback.trim()) {
      setError('Selecione o canal e descreva o aprendizado/feedback.');
      return;
    }

    setSubmitting(true);
    setError(null);
    try {
      const resp = await addPitfall(channelSlug, { feedback: feedback.trim() });
      setResult(resp);
      setFeedback('');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Erro ao consolidar pitfall');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-sm p-4">
      <div className="w-full max-w-md rounded-[22px] bg-[#0f110f] border border-studio-border shadow-panel overflow-hidden">
        <div className="px-5 py-4 border-b border-studio-border flex items-center justify-between">
          <div className="flex items-center gap-2">
            <span className="w-6 h-6 rounded-lg bg-amber-500/15 border border-amber-500/30 flex items-center justify-center">
              <ShieldAlert className="w-3.5 h-3.5 text-amber-400" />
            </span>
            <h3 className="text-sm font-semibold text-studio-text">
              Adicionar Pitfall (Auto-Learning)
            </h3>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-lg hover:bg-studio-elevated text-studio-muted hover:text-studio-text transition-colors"
            aria-label="Fechar"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="p-5 space-y-4">
          {error && (
            <div className="rounded-xl bg-rose-500/15 border border-rose-500/35 px-3.5 py-2.5 text-xs text-rose-200">
              {error}
            </div>
          )}

          {result && (
            <div className="rounded-xl bg-limecore/10 border border-limecore/30 p-3.5 space-y-1.5 text-xs">
              <div className="flex items-center gap-1.5 font-semibold text-limecore">
                <CheckCircle2 className="w-4 h-4" />
                Regra consolidada ({result.total_rules}/25)
              </div>
              <p className="text-studio-text font-mono text-[11px] bg-[#161916] border border-studio-border rounded-lg p-2">
                {result.consolidated_rule}
              </p>
              <p className="text-[10px] text-studio-muted font-mono truncate">
                {result.pitfalls_path}
              </p>
            </div>
          )}

          <div>
            <label className="block text-xs font-medium text-studio-muted mb-1.5">Canal</label>
            <select
              value={channelSlug}
              onChange={(e) => setChannelSlug(e.target.value)}
              className="w-full rounded-xl bg-[#161916] border border-studio-border px-3 py-2.5 text-xs text-studio-text focus:outline-none focus:border-limecore"
            >
              {channels.map((ch) => (
                <option key={ch.slug} value={ch.slug}>
                  {ch.name} ({ch.slug})
                </option>
              ))}
            </select>
          </div>

          <div>
            <label className="block text-xs font-medium text-studio-muted mb-1.5">
              Feedback / Erro observado
            </label>
            <textarea
              rows={4}
              value={feedback}
              onChange={(e) => setFeedback(e.target.value)}
              placeholder="Ex: Evitar usar termos gráficos explícitos nos primeiros 30s para não acionar restrição de monetização."
              className="w-full rounded-xl bg-[#161916] border border-studio-border p-3 text-xs text-studio-text placeholder:text-studio-subtle focus:outline-none focus:border-limecore"
            />
            <p className="mt-1.5 text-[11px] text-studio-subtle">
              O modelo de learning consolida em 1 regra objetiva no arquivo{' '}
              <code className="font-mono text-studio-muted">skills/pitfalls.md</code> (teto rígido
              de 25 regras).
            </p>
          </div>

          <div className="flex items-center justify-end gap-2.5 pt-3 border-t border-studio-border">
            <button
              type="button"
              onClick={onClose}
              className="px-4 py-2 rounded-full bg-[#161916] hover:bg-studio-elevated border border-studio-border text-xs font-medium text-studio-muted hover:text-studio-text transition-colors"
            >
              Fechar
            </button>
            <button
              type="submit"
              disabled={submitting}
              className="px-5 py-2 rounded-full bg-limecore hover:bg-limecore-bright text-xs font-bold text-[#0b0f06] shadow-lime transition-colors disabled:opacity-50"
            >
              {submitting ? 'Consolidando...' : 'Consolidar Regra'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}

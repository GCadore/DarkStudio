import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AlertTriangle } from 'lucide-react';
import {
  addPitfall,
  createJob,
  fetchChannels,
  fetchJobDetail,
  fetchJobs,
  runJob,
} from './api';
import { ChannelFeedView } from './components/ChannelFeedView';
import { HomeSummaryView } from './components/HomeSummaryView';
import { AddPitfallModal, NewJobModal } from './components/Modals';
import { PortalKanbanView } from './components/PortalKanbanView';
import { ReviewStudioView } from './components/ReviewStudioView';
import { SettingsView } from './components/SettingsView';
import { Sidebar, type NavSection } from './components/Sidebar';
import { TeamPipelineView } from './components/TeamPipelineView';
import type {
  ChannelOverview,
  FeedEventItem,
  JobDetailResponse,
  JobRow,
  PipelineEvent,
} from './types';

const MAX_FEED_EVENTS = 250;

export function App() {
  const [activeSection, setActiveSection] = useState<NavSection>('portal');
  const [activeChannelSlug, setActiveChannelSlug] = useState<string | null>(null);
  const [portalChannelFilter, setPortalChannelFilter] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState('');

  const [channels, setChannels] = useState<ChannelOverview[]>([]);
  const [jobs, setJobs] = useState<JobRow[]>([]);
  const [activeStageByJob, setActiveStageByJob] = useState<Record<string, string>>({});

  const [selectedJobId, setSelectedJobId] = useState<string | null>(null);
  const [jobDetail, setJobDetail] = useState<JobDetailResponse | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);

  const [events, setEvents] = useState<FeedEventItem[]>([]);
  const [sseStatus, setSseStatus] = useState<'connecting' | 'connected' | 'disconnected'>(
    'connecting',
  );

  const [isRefreshing, setIsRefreshing] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [showNewJobModal, setShowNewJobModal] = useState(false);
  const [showPitfallModal, setShowPitfallModal] = useState(false);

  const searchInputRef = useRef<HTMLInputElement>(null);
  const selectedJobIdRef = useRef<string | null>(null);
  selectedJobIdRef.current = selectedJobId;
  const refreshTimerRef = useRef<number | null>(null);

  const loadOverview = useCallback(async () => {
    setIsRefreshing(true);
    try {
      const [chList, jobList] = await Promise.all([fetchChannels(), fetchJobs(null)]);
      setChannels(chList);
      setJobs(jobList);
      setLoadError(null);
      setActiveChannelSlug((prev) => prev ?? chList[0]?.slug ?? null);
    } catch (err) {
      setLoadError(
        err instanceof Error ? err.message : 'Falha ao conectar com a API do DarkOps',
      );
    } finally {
      setIsRefreshing(false);
    }
  }, []);

  const loadJobDetail = useCallback(async (jobId: string) => {
    setDetailLoading(true);
    setDetailError(null);
    try {
      const detail = await fetchJobDetail(jobId);
      setJobDetail(detail);
      const currentStage =
        detail.stages.find((s) => s.status === 'running' || s.status === 'waiting_approval') ??
        detail.stages.find((s) => s.status === 'failed');
      if (currentStage) {
        setActiveStageByJob((prev) => ({ ...prev, [jobId]: currentStage.stage }));
      }
    } catch (err) {
      setDetailError(err instanceof Error ? err.message : 'Falha ao carregar detalhes do job');
    } finally {
      setDetailLoading(false);
    }
  }, []);

  const scheduleBackgroundRefresh = useCallback(() => {
    if (refreshTimerRef.current !== null) return;
    refreshTimerRef.current = window.setTimeout(() => {
      refreshTimerRef.current = null;
      void loadOverview();
      if (selectedJobIdRef.current) {
        void loadJobDetail(selectedJobIdRef.current);
      }
    }, 350);
  }, [loadOverview, loadJobDetail]);

  // Initial load
  useEffect(() => {
    void loadOverview();
  }, [loadOverview]);

  // Load selected job detail when job changes
  useEffect(() => {
    if (!selectedJobId) {
      setJobDetail(null);
      setDetailError(null);
      return;
    }
    void loadJobDetail(selectedJobId);
  }, [selectedJobId, loadJobDetail]);

  // Auto-pick a relevant job when entering Review without a selected job
  useEffect(() => {
    if (activeSection === 'review' && !selectedJobId && jobs.length > 0) {
      const preferred =
        jobs.find((j) => j.status === 'waiting_approval') ??
        jobs.find((j) => j.status === 'running') ??
        jobs[0];
      if (preferred) {
        setSelectedJobId(preferred.id);
      }
    }
  }, [activeSection, selectedJobId, jobs]);

  // Ctrl+K / Cmd+K shortcut for sidebar quick search
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        searchInputRef.current?.focus();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  // Connect live SSE stream
  useEffect(() => {
    setSseStatus('connecting');
    const source = new EventSource('/api/events');

    source.onopen = () => setSseStatus('connected');
    source.onerror = () => {
      setSseStatus(source.readyState === EventSource.CLOSED ? 'disconnected' : 'connecting');
    };

    const handlePipelineEvent = (msg: MessageEvent<string>) => {
      try {
        const parsed = JSON.parse(msg.data) as PipelineEvent;
        const item: FeedEventItem = {
          id: `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
          event: parsed,
        };
        setEvents((prev) => [item, ...prev].slice(0, MAX_FEED_EVENTS));

        if (
          parsed.type === 'stage_started' ||
          parsed.type === 'stage_waiting_approval' ||
          parsed.type === 'stage_failed' ||
          parsed.type === 'stage_completed'
        ) {
          setActiveStageByJob((prev) => ({ ...prev, [parsed.job_id]: parsed.stage }));
        }

        if (parsed.type !== 'worker_log') {
          scheduleBackgroundRefresh();
        }
      } catch {
        // Ignore malformed payloads
      }
    };

    source.addEventListener('pipeline_event', handlePipelineEvent as EventListener);
    return () => {
      source.removeEventListener('pipeline_event', handlePipelineEvent as EventListener);
      source.close();
      if (refreshTimerRef.current !== null) {
        window.clearTimeout(refreshTimerRef.current);
        refreshTimerRef.current = null;
      }
    };
  }, [scheduleBackgroundRefresh]);

  const filteredJobs = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return jobs;
    return jobs.filter(
      (j) =>
        j.topic.toLowerCase().includes(q) ||
        j.id.toLowerCase().includes(q) ||
        j.channel_slug.toLowerCase().includes(q) ||
        j.status.toLowerCase().includes(q),
    );
  }, [jobs, searchQuery]);

  const portalJobs = useMemo(() => {
    if (!portalChannelFilter) return filteredJobs;
    return filteredJobs.filter((j) => j.channel_slug === portalChannelFilter);
  }, [filteredJobs, portalChannelFilter]);

  const activeChannelObj = useMemo(() => {
    if (channels.length === 0) return null;
    return channels.find((c) => c.slug === activeChannelSlug) ?? channels[0];
  }, [channels, activeChannelSlug]);

  const handleOpenReview = useCallback(
    (jobId?: string) => {
      if (jobId) {
        setSelectedJobId(jobId);
      } else if (!selectedJobId && jobs.length > 0) {
        const next = jobs.find((j) => j.status === 'waiting_approval') ?? jobs[0];
        if (next) setSelectedJobId(next.id);
      }
      setActiveSection('review');
    },
    [jobs, selectedJobId],
  );

  const handleSelectChannel = useCallback((slug: string) => {
    setActiveChannelSlug(slug);
    setActiveSection('channel');
  }, []);

  const handleRunJob = useCallback(
    async (jobId: string) => {
      try {
        await runJob(jobId);
        await loadOverview();
        if (selectedJobIdRef.current === jobId) {
          await loadJobDetail(jobId);
        }
      } catch (err) {
        setLoadError(err instanceof Error ? err.message : 'Erro ao iniciar job');
      }
    },
    [loadOverview, loadJobDetail],
  );

  const handleCreateJobQuick = useCallback(
    async (channelSlug: string, topic: string) => {
      const created = await createJob({
        channel_slug: channelSlug,
        topic: topic.trim() || null,
        auto_run: true,
      });
      setSelectedJobId(created.id);
      await loadOverview();
    },
    [loadOverview],
  );

  const handleCreateDiscoveryJob = useCallback(
    async (channelSlug: string) => {
      const created = await createJob({
        channel_slug: channelSlug,
        topic: null,
        auto_run: true,
      });
      setSelectedJobId(created.id);
      await loadOverview();
      setActiveSection('review');
    },
    [loadOverview],
  );

  const handleAddPitfallQuick = useCallback(
    async (channelSlug: string, feedback: string) => {
      await addPitfall(channelSlug, { feedback });
      await loadOverview();
    },
    [loadOverview],
  );

  return (
    <div className="min-h-screen lg:h-screen bg-studio-canvas text-studio-text p-2.5 sm:p-3 flex flex-col lg:flex-row gap-3 lg:overflow-hidden">
      <Sidebar
        activeSection={activeSection}
        activeChannelSlug={activeChannelSlug}
        channels={channels}
        jobs={jobs}
        sseStatus={sseStatus}
        isRefreshing={isRefreshing}
        searchQuery={searchQuery}
        searchInputRef={searchInputRef}
        onSearchChange={setSearchQuery}
        onSelectSection={setActiveSection}
        onSelectChannel={handleSelectChannel}
        onOpenNewJob={() => setShowNewJobModal(true)}
        onRefresh={() => void loadOverview()}
      />

      <main className="studio-panel flex-1 min-w-0 flex flex-col overflow-hidden">
        {loadError && (
          <div className="mx-4 mt-3 rounded-xl bg-rose-500/15 border border-rose-500/40 px-4 py-2.5 text-xs text-rose-200 flex items-center justify-between gap-3 shrink-0">
            <div className="flex items-center gap-2">
              <AlertTriangle className="w-4 h-4 text-rose-400 shrink-0" />
              <span>{loadError}</span>
            </div>
            <button
              type="button"
              onClick={() => void loadOverview()}
              className="px-3 py-1 rounded-full bg-rose-500/20 hover:bg-rose-500/30 text-rose-100 font-semibold transition-colors"
            >
              Tentar novamente
            </button>
          </div>
        )}

        <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
          {activeSection === 'home' && (
            <HomeSummaryView
              channels={channels}
              jobs={filteredJobs}
              events={events}
              sseStatus={sseStatus}
              onSelectChannel={handleSelectChannel}
              onOpenReview={handleOpenReview}
              onOpenPortal={() => setActiveSection('portal')}
              onOpenNewJob={() => setShowNewJobModal(true)}
              onOpenAddPitfall={() => setShowPitfallModal(true)}
              onCreateDiscoveryJob={handleCreateDiscoveryJob}
            />
          )}

          {activeSection === 'portal' && (
            <PortalKanbanView
              channels={channels}
              selectedChannel={portalChannelFilter}
              jobs={portalJobs}
              activeStageByJob={activeStageByJob}
              onSelectChannel={setPortalChannelFilter}
              onOpenReview={(id) => handleOpenReview(id)}
              onOpenNewJob={() => setShowNewJobModal(true)}
              onOpenAddPitfall={() => setShowPitfallModal(true)}
              onRunJob={handleRunJob}
            />
          )}

          {activeSection === 'review' && (
            <ReviewStudioView
              jobs={filteredJobs}
              selectedJobId={selectedJobId}
              detail={jobDetail}
              loading={detailLoading}
              error={detailError}
              onSelectJob={setSelectedJobId}
              onBackToPortal={() => setActiveSection('portal')}
              onReload={async () => {
                await loadOverview();
                if (selectedJobIdRef.current) {
                  await loadJobDetail(selectedJobIdRef.current);
                }
              }}
              onRunJob={handleRunJob}
            />
          )}

          {activeSection === 'team' && (
            <TeamPipelineView
              channels={channels}
              jobs={filteredJobs}
              events={events}
              activeStageByJob={activeStageByJob}
              onOpenNewJob={() => setShowNewJobModal(true)}
              onOpenAddPitfall={() => setShowPitfallModal(true)}
              onOpenReview={(id) => handleOpenReview(id)}
            />
          )}

          {activeSection === 'settings' && (
            <SettingsView
              channels={channels}
              sseStatus={sseStatus}
              onOpenAddPitfall={() => setShowPitfallModal(true)}
              onRefresh={() => void loadOverview()}
            />
          )}

          {activeSection === 'channel' && activeChannelObj && (
            <ChannelFeedView
              channel={activeChannelObj}
              jobs={filteredJobs.filter((j) => j.channel_slug === activeChannelObj.slug)}
              events={events}
              activeStageByJob={activeStageByJob}
              onOpenReview={(id) => handleOpenReview(id)}
              onOpenPortal={() => {
                setPortalChannelFilter(activeChannelObj.slug);
                setActiveSection('portal');
              }}
              onCreateJobQuick={(topic) => handleCreateJobQuick(activeChannelObj.slug, topic)}
              onAddPitfallQuick={(feedback) =>
                handleAddPitfallQuick(activeChannelObj.slug, feedback)
              }
              onRunJob={handleRunJob}
            />
          )}

          {activeSection === 'channel' && !activeChannelObj && (
            <div className="flex-1 flex flex-col items-center justify-center p-8 text-center text-studio-muted gap-3">
              <p className="text-sm">Nenhum canal carregado ainda.</p>
              <button
                type="button"
                onClick={() => void loadOverview()}
                className="px-4 py-2 rounded-full bg-limecore text-[#0b0f06] text-xs font-bold shadow-lime"
              >
                Recarregar canais
              </button>
            </div>
          )}
        </div>
      </main>

      {showNewJobModal && (
        <NewJobModal
          channels={channels}
          defaultChannelSlug={
            activeSection === 'channel' ? activeChannelSlug : portalChannelFilter
          }
          onClose={() => setShowNewJobModal(false)}
          onCreated={(job) => {
            setShowNewJobModal(false);
            setSelectedJobId(job.id);
            setActiveSection('review');
            void loadOverview();
          }}
        />
      )}

      {showPitfallModal && (
        <AddPitfallModal
          channels={channels}
          defaultChannelSlug={
            activeSection === 'channel' ? activeChannelSlug : portalChannelFilter
          }
          onClose={() => setShowPitfallModal(false)}
        />
      )}
    </div>
  );
}

export default App;

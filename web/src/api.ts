import type {
  AddPitfallRequest,
  AddPitfallResponse,
  ApproveStageRequest,
  ChannelOverview,
  CreateJobRequest,
  JobDetailResponse,
  JobRow,
  RetryStageRequest,
} from './types';

class ApiError extends Error {
  status: number;
  code?: string;

  constructor(status: number, message: string, code?: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers ?? {}),
    },
    ...init,
  });

  if (!res.ok) {
    let message = `HTTP ${res.status}`;
    let code: string | undefined;
    try {
      const payload = await res.json();
      if (payload?.error?.message) {
        message = payload.error.message;
        code = payload.error.code;
      }
    } catch {
      // Fallback to status text
    }
    throw new ApiError(res.status, message, code);
  }

  return res.json() as Promise<T>;
}

export function fetchChannels(): Promise<ChannelOverview[]> {
  return requestJson<ChannelOverview[]>('/api/channels');
}

export function fetchJobs(channelSlug?: string | null): Promise<JobRow[]> {
  const query = channelSlug ? `?channel=${encodeURIComponent(channelSlug)}` : '';
  return requestJson<JobRow[]>(`/api/jobs${query}`);
}

export function fetchJobDetail(jobId: string): Promise<JobDetailResponse> {
  return requestJson<JobDetailResponse>(`/api/jobs/${encodeURIComponent(jobId)}`);
}

export function createJob(payload: CreateJobRequest): Promise<JobRow> {
  return requestJson<JobRow>('/api/jobs', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export function runJob(jobId: string): Promise<{ status: string; job_id: string }> {
  return requestJson<{ status: string; job_id: string }>(
    `/api/jobs/${encodeURIComponent(jobId)}/run`,
    {
      method: 'POST',
      body: JSON.stringify({}),
    },
  );
}

export function approveStage(
  jobId: string,
  stage: string,
  payload: ApproveStageRequest,
): Promise<JobRow> {
  return requestJson<JobRow>(
    `/api/jobs/${encodeURIComponent(jobId)}/stages/${encodeURIComponent(stage)}/approve`,
    {
      method: 'POST',
      body: JSON.stringify(payload),
    },
  );
}

export function retryStage(
  jobId: string,
  stage: string,
  payload: RetryStageRequest,
): Promise<JobRow> {
  return requestJson<JobRow>(
    `/api/jobs/${encodeURIComponent(jobId)}/stages/${encodeURIComponent(stage)}/retry`,
    {
      method: 'POST',
      body: JSON.stringify(payload),
    },
  );
}

export function addPitfall(
  channelSlug: string,
  payload: AddPitfallRequest,
): Promise<AddPitfallResponse> {
  return requestJson<AddPitfallResponse>(
    `/api/channels/${encodeURIComponent(channelSlug)}/pitfalls`,
    {
      method: 'POST',
      body: JSON.stringify(payload),
    },
  );
}

export function formatUsd(value: number | null | undefined): string {
  if (value === null || value === undefined || Number.isNaN(value)) return '—';
  if (value === 0) return '$0.00';
  if (value < 0.01) return `$${value.toFixed(4)}`;
  return `$${value.toFixed(2)}`;
}

export function formatRelativeTime(iso: string | null | undefined): string {
  if (!iso) return '—';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const diffSec = Math.floor((Date.now() - date.getTime()) / 1000);
  if (diffSec < 10) return 'agora';
  if (diffSec < 60) return `${diffSec}s atrás`;
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin}m atrás`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `${diffHr}h atrás`;
  return date.toLocaleDateString('pt-BR', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });
}

// SSE streaming client for POST endpoints (draft, short/draft, references/analyze)

export interface SseEvent {
  event: string;
  data: string;
}

export function getAuthHeaders(): Record<string, string> {
  const token = window.localStorage.getItem('nf-api-key');
  if (token && token.trim().length > 0) {
    return { Authorization: `Bearer ${token.trim()}` };
  }
  return {};
}

export async function streamSsePost(
  url: string,
  body: unknown,
  handlers: {
    onEvent: (ev: SseEvent) => void;
    onError?: (err: Error) => void;
  },
  signal?: AbortSignal,
): Promise<void> {
  const response = await fetch(url, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      Accept: 'text/event-stream',
      ...getAuthHeaders(),
    },
    body: JSON.stringify(body ?? {}),
    signal,
  });

  if (!response.ok) {
    let detail = `${response.status} ${response.statusText}`;
    try {
      const text = await response.text();
      if (text) {
        try {
          const parsed = JSON.parse(text) as { error?: string; message?: string };
          detail = parsed.error || parsed.message || text;
        } catch {
          detail = text;
        }
      }
    } catch {
      // ignore body read error
    }
    throw new Error(detail);
  }

  if (!response.body) {
    throw new Error('SSE stream body unavailable');
  }

  const reader = response.body.getReader();
  const decoder = new TextDecoder('utf-8');
  let buffer = '';

  const dispatchBlock = (block: string) => {
    const trimmed = block.trim();
    if (!trimmed) return;
    let eventName = 'message';
    const dataLines: string[] = [];
    for (const rawLine of trimmed.split(/\r?\n/)) {
      if (rawLine.startsWith(':')) continue;
      if (rawLine.startsWith('event:')) {
        eventName = rawLine.slice(6).trim();
      } else if (rawLine.startsWith('data:')) {
        dataLines.push(rawLine.slice(5).trimStart());
      }
    }
    if (dataLines.length > 0) {
      handlers.onEvent({ event: eventName, data: dataLines.join('\n') });
    }
  };

  try {
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const parts = buffer.split(/\r?\n\r?\n/);
      buffer = parts.pop() ?? '';
      for (const part of parts) {
        dispatchBlock(part);
      }
    }
    if (buffer.trim()) {
      dispatchBlock(buffer);
    }
  } catch (err) {
    if (err instanceof DOMException && err.name === 'AbortError') {
      return;
    }
    const e = err instanceof Error ? err : new Error(String(err));
    handlers.onError?.(e);
    throw e;
  } finally {
    reader.releaseLock();
  }
}

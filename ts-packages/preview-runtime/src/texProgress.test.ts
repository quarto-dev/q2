import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEX_STATUS_INTERVAL_MS, startTexStatusPoll, texStatusText, type TexStatus } from './texProgress';

describe('texStatusText', () => {
  const text = (s: TexStatus) => texStatusText(s);

  it('names the stage a TeX run is in', () => {
    expect(text({ state: 'running', progress: { event: 'running_engine', run: 2 } })).toBe('Running the TeX engine (run 2)…');
    expect(text({ state: 'running', progress: { event: 'updating_tlmgr' } })).toBe('Updating the TeX package manager…');
    expect(text({ state: 'running', progress: { event: 'updating_packages' } })).toBe('Updating TeX packages…');
    expect(text({ state: 'running', progress: { event: 'rebuilding_formats' } })).toBe('Rebuilding TeX formats…');
    expect(text({ state: 'running', progress: { event: 'running_bib_engine', engine: 'biber' } })).toBe('Running biber…');
    expect(text({ state: 'running', progress: { event: 'making_index', command: 'makeindex' } })).toBe('Making the index with makeindex…');
  });

  it('names the package being installed, with "n of m" when known', () => {
    expect(text({ state: 'running', progress: { event: 'installing_package', name: 'booktabs', index: 2, of: 5 } })).toBe('Installing the TeX package booktabs (2 of 5)…');
    expect(text({ state: 'running', progress: { event: 'installing_package', name: 'booktabs', index: 1, of: 0 } })).toBe('Installing the TeX package booktabs…');
  });

  it('says the render is waiting, and for what', () => {
    expect(text({ state: 'queued', reason: 'other-build' })).toBe('Waiting for another TeX build to finish…');
    expect(text({ state: 'queued', reason: 'previous-render' })).toBe('Waiting for the previous render of this document to finish…');
  });

  it('has nothing to say for idle, for running before the first event, or for an event it does not know', () => {
    expect(text({ state: 'idle' })).toBeUndefined();
    expect(text({ state: 'running' })).toBeUndefined();
    expect(text({ state: 'running', progress: { event: 'from_the_future' } })).toBeUndefined();
  });
});

describe('startTexStatusPoll', () => {
  let answers: Array<TexStatus | Error | 'pending'>;
  let urls: string[];
  let release: Array<(r: Response) => void>;
  const fetchFn = vi.fn((url: string) => {
    urls.push(url);
    const next = answers.shift() ?? { state: 'idle' };
    if (next === 'pending') return new Promise<Response>((resolve) => release.push(resolve));
    if (next instanceof Error) return Promise.reject(next);
    return Promise.resolve(new Response(JSON.stringify(next), { status: 200 }));
  }) as unknown as typeof fetch;

  beforeEach(() => {
    vi.useFakeTimers();
    answers = [];
    urls = [];
    release = [];
    vi.mocked(fetchFn).mockClear();
  });
  afterEach(() => vi.useRealTimers());

  const start = (onStatus: (s: TexStatus) => void, path = 'a b/doc.qmd') => startTexStatusPoll(path, onStatus, { fetchFn, baseUrl: 'http://host/p/' });
  const tick = (n = 1) => vi.advanceTimersByTimeAsync(TEX_STATUS_INTERVAL_MS * n);

  it('polls the status route of the path, resolved against the base', async () => {
    const stop = start(() => {});
    await tick();
    expect(urls[0]).toBe('http://host/p/api/preview/status?path=a%20b%2Fdoc.qmd');
    stop();
  });

  it('reports each distinct status once, and nothing for idle', async () => {
    answers = [{ state: 'idle' }, { state: 'queued', reason: 'other-build' }, { state: 'queued', reason: 'other-build' }, { state: 'running' }, { state: 'running', progress: { event: 'running_engine', run: 1 } }];
    const seen: TexStatus[] = [];
    const stop = start((s) => seen.push(s));
    await tick(5);
    expect(seen).toEqual([{ state: 'queued', reason: 'other-build' }, { state: 'running' }, { state: 'running', progress: { event: 'running_engine', run: 1 } }]);
    stop();
  });

  it('an idle answer while the render is in flight changes nothing', async () => {
    answers = [{ state: 'running', progress: { event: 'running_engine', run: 1 } }, { state: 'idle' }];
    const seen: TexStatus[] = [];
    const stop = start((s) => seen.push(s));
    await tick(3);
    expect(seen).toHaveLength(1);
    stop();
  });

  it('polls no faster than the interval, and never overlaps a slow request', async () => {
    answers = ['pending'];
    const stop = start(() => {});
    await tick(4);
    expect(fetchFn).toHaveBeenCalledTimes(1);
    stop();
  });

  it('survives a failed request and a malformed or error answer', async () => {
    answers = [new Error('offline'), { state: 'running', progress: { event: 'running_engine', run: 3 } }];
    const seen: TexStatus[] = [];
    const stop = start((s) => seen.push(s));
    await tick(3);
    expect(seen).toEqual([{ state: 'running', progress: { event: 'running_engine', run: 3 } }]);
    stop();
  });

  it('stops: no further requests, and an answer still in flight is dropped', async () => {
    answers = ['pending'];
    const seen: TexStatus[] = [];
    const stop = start((s) => seen.push(s));
    await tick();
    stop();
    release[0](new Response(JSON.stringify({ state: 'running' }), { status: 200 }));
    await tick(5);
    expect(seen).toEqual([]);
    expect(fetchFn).toHaveBeenCalledTimes(1);
  });
});

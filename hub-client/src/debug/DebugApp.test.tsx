// @vitest-environment jsdom

import { StrictMode } from 'react'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { RepoContext } from '@automerge/automerge-repo-react-hooks'
import type { AutomergeUrl, Repo } from '@automerge/automerge-repo'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { DebugApp } from './DebugApp'
import { createInspectorRepo, createLocalStorageRepo } from './services/repo'

let activeRepo: Repo | null = null

vi.mock('./hooks/useDebugAuthGate', () => ({
  useDebugAuthGate: () => ({ state: 'authed', user: { id: 'test-user' } }),
}))

vi.mock('./services/repo', () => ({
  createInspectorRepo: vi.fn(),
  createLocalStorageRepo: vi.fn(),
  defaultSyncServerUrl: () => 'ws://localhost/ws',
}))

vi.mock('./components/DocumentList', () => ({ DocumentList: () => null }))
vi.mock('./components/MessageLog', () => ({ MessageLog: () => null }))
vi.mock('./components/QuickPick', () => ({ QuickPick: () => null }))
vi.mock('./components/StoredLocalDocs', () => ({ StoredLocalDocs: () => null }))
vi.mock('./components/DocumentViewer', () => ({
  DocumentViewer: () => (
    <RepoContext.Consumer>
      {(repo) => {
        activeRepo = repo
        return null
      }}
    </RepoContext.Consumer>
  ),
}))

describe('DebugApp repository lifecycle', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    activeRepo = null
  })

  it('keeps the retained StrictMode repository alive and releases every repository once', async () => {
    const events: string[] = []
    const instances: Array<{
      repo: Repo
      shutdown: ReturnType<typeof vi.fn>
    }> = []

    vi.mocked(createInspectorRepo).mockImplementation(() => {
      const id = instances.length + 1
      let shutDown = false
      const find = vi.fn(async () => {
        if (shutDown) throw new Error(`Repository ${id} is shut down`)
        return {}
      })
      const repo = { find, peerId: `peer-${id}` } as unknown as Repo
      const shutdown = vi.fn(() => {
        shutDown = true
        events.push(`shutdown:${id}`)
      })
      events.push(`create:${id}`)
      const instance = { repo, shutdown }
      instances.push(instance)
      return instance as ReturnType<typeof createInspectorRepo>
    })

    const view = render(
      <StrictMode>
        <DebugApp />
      </StrictMode>,
    )

    expect(events).toEqual(['create:1', 'shutdown:1', 'create:2'])
    expect(instances).toHaveLength(2)
    expect(instances[0].shutdown).toHaveBeenCalledTimes(1)
    expect(instances[1].shutdown).not.toHaveBeenCalled()
    expect(activeRepo).toBe(instances[1].repo)

    await act(async () => {
      await expect(
        activeRepo!.find('automerge:active-document' as AutomergeUrl),
      ).resolves.toEqual({})
    })

    view.unmount()

    expect(events).toEqual([
      'create:1',
      'shutdown:1',
      'create:2',
      'shutdown:2',
    ])
    expect(instances[0].shutdown).toHaveBeenCalledTimes(1)
    expect(instances[1].shutdown).toHaveBeenCalledTimes(1)
  })

  it('rebuilds manually with the edited URL and preserves mode switching', () => {
    const serverShutdowns: Array<ReturnType<typeof vi.fn>> = []
    const localShutdowns: Array<ReturnType<typeof vi.fn>> = []

    vi.mocked(createInspectorRepo).mockImplementation(() => {
      const shutdown = vi.fn()
      serverShutdowns.push(shutdown)
      return {
        repo: { peerId: `server-peer-${serverShutdowns.length}` },
        shutdown,
      } as unknown as ReturnType<typeof createInspectorRepo>
    })
    vi.mocked(createLocalStorageRepo).mockImplementation(() => {
      const shutdown = vi.fn()
      localShutdowns.push(shutdown)
      return {
        repo: { peerId: `local-peer-${localShutdowns.length}` },
        shutdown,
      } as unknown as ReturnType<typeof createLocalStorageRepo>
    })

    const view = render(<DebugApp />)
    expect(createInspectorRepo).toHaveBeenCalledTimes(1)

    fireEvent.change(screen.getByLabelText('Sync Server:'), {
      target: { value: 'ws://edited.example/ws' },
    })
    expect(createInspectorRepo).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: 'Connect' }))
    expect(serverShutdowns[0]).toHaveBeenCalledTimes(1)
    expect(createInspectorRepo).toHaveBeenCalledTimes(2)
    expect(createInspectorRepo).toHaveBeenLastCalledWith(
      expect.objectContaining({ syncServerUrl: 'ws://edited.example/ws' }),
    )

    fireEvent.click(screen.getByRole('tab', { name: 'Local IndexedDB' }))
    expect(serverShutdowns[1]).toHaveBeenCalledTimes(1)
    expect(createLocalStorageRepo).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: 'Reload from disk' }))
    expect(localShutdowns[0]).toHaveBeenCalledTimes(1)
    expect(createLocalStorageRepo).toHaveBeenCalledTimes(2)

    fireEvent.click(screen.getByRole('tab', { name: 'Server (live)' }))
    expect(localShutdowns[1]).toHaveBeenCalledTimes(1)
    expect(createInspectorRepo).toHaveBeenCalledTimes(3)
    expect(createInspectorRepo).toHaveBeenLastCalledWith(
      expect.objectContaining({ syncServerUrl: 'ws://edited.example/ws' }),
    )

    view.unmount()
    expect(serverShutdowns[2]).toHaveBeenCalledTimes(1)
  })
})

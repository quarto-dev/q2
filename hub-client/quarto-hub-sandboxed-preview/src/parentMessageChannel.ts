export interface ParentMessageChannel {
    accepts: (event: MessageEvent) => boolean;
    post: (data: unknown) => void;
}

export function createParentMessageChannel(
    getParent: () => Window,
): ParentMessageChannel {
    let pinnedOrigin: string | null = null;
    let initialReadySent = false;

    return {
        accepts(event) {
            if (event.source !== getParent()) return false;
            if (pinnedOrigin === null) {
                pinnedOrigin = event.origin;
                return true;
            }
            return event.origin === pinnedOrigin;
        },
        post(data) {
            if (pinnedOrigin !== null) {
                getParent().postMessage(data, pinnedOrigin);
                return;
            }
            const initialReady = !initialReadySent &&
                typeof data === 'object' && data !== null &&
                Object.keys(data).length === 1 &&
                (data as { type?: unknown }).type === 'IFRAME_READY';
            if (!initialReady) return;
            initialReadySent = true;
            getParent().postMessage(data, '*');
        },
    };
}

export const parentMessageChannel = createParentMessageChannel(() => window.parent);

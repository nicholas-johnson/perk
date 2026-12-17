import type { test as base } from 'playwright/test';
export { expect } from 'playwright/test';
export interface MockReply {
  delay?: number;
  abort?: boolean;
  status?: number;
  json?: unknown;
  body?: string;
  contentType?: string;
}
export interface Perk {
  step(step: Record<string, unknown>): Promise<void>;
  startTracking(): Promise<void>;
  expectNoRequests(): Promise<void>;
  expectNoErrors(): Promise<void>;
  expectNoPageReload(): Promise<void>;
  expectNoJavaScript(): Promise<void>;
  expectAccessible(): Promise<void>;
  expectSourceCalls(name: string, count: number): Promise<void>;
  expectAction(path: string): Promise<void>;
  expectServerRendered(selector?: string, text?: string): Promise<void>;
  expectNoRenderMismatch(selector?: string): Promise<void>;
  loginAs(user: string): Promise<void>;
  mockRequest(path: string, response: MockReply): Promise<void>;
  mockAction(path: string, response: MockReply): Promise<void>;
  setup(options: {
    fixtures?: {
      user?: string;
      time?: string;
      offline?: boolean;
      viewport?: { width: number; height: number };
    };
    mock?: { requests?: Record<string, MockReply>; actions?: Record<string, MockReply> };
  }): Promise<void>;
}
export const test: ReturnType<typeof base.extend<{ perk: Perk }>>;

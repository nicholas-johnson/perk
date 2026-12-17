// CI copies this next to the file emitted by "perk types -p account-demo".
import type { ClientSources, Handoff } from "./perk";

declare const page: Handoff<"/notifications">;
declare const client: ClientSources<"/account">;
const name: string | undefined = page.s.account?.displayName;
const days: number | undefined = page.s.preferences?.days;
const description: string | undefined = client.activity?.items?.[0]?.description;
// @ts-expect-error The account's email was never projected.
page.s.account?.email;
// @ts-expect-error Private IDs do not appear on list items.
client.activity?.items?.[0]?.accountId;
// @ts-expect-error Numeric leaves are not strings.
const text: string | undefined = page.s.preferences?.days;

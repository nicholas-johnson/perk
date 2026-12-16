// Check this fixture alongside the declarations from perk types --operations.
import { digest, viewer, save_digest } from "$operations";

async function settings() {
  const [account, prefs] = await Promise.all([viewer(), digest()]);
  const label: string = account.name;
  const result = await save_digest({ days: prefs.days });
  // @ts-expect-error the upstream email is absent from the public view
  account.email;
  // @ts-expect-error command arguments must match the server contract
  await save_digest({ days: "three" });
  return [label, result.days] as const;
}

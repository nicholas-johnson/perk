async function post(path, input) {
  const response = await fetch(new URL(path, location.origin), {
    method: "POST", mode: "same-origin", credentials: "same-origin", redirect: "error",
    headers: { "content-type": "application/json" }, body: JSON.stringify(input)
  });
  const result = await response.json();
  if (!response.ok) throw Object.assign(new Error(result.error), { status: response.status });
  return result;
}

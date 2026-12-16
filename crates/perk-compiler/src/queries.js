let queue = [];
function query(name, input) {
  return new Promise((resolve, reject) => {
    if (queue.length === 32) queue = [];
    const batch = queue;
    batch.push({ name, input, resolve, reject });
    if (batch.length !== 1) return;
    queueMicrotask(async () => {
      if (queue === batch) queue = [];
      try {
        const results = await post("/_perk/query", batch.map(q => [q.name, q.input]));
        if (!Array.isArray(results) || results.length !== batch.length) throw Error("Invalid query response");
        results.forEach((reply, i) => {
          if ("error" in reply) batch[i].reject(Object.assign(Error(reply.error), { status: reply.status }));
          else batch[i].resolve(reply.value);
        });
      } catch (error) {
        for (const q of batch) q.reject(error);
      }
    });
  });
}

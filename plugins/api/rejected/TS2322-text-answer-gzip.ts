tx.listen({
  address: "127.0.0.1:8080",
  answer: () => ({ body: "hello", gzip: "yes" }),
});

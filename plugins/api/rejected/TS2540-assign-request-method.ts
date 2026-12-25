const answer = (request: Incoming): Answer => {
  request.method = "GET";
  return {};
};

export { answer };

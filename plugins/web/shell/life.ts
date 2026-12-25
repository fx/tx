const REASON = "the face failed";

let life = new AbortController();

const end = (): void => life.abort(REASON);

const renew = (): void => {
  if (life.signal.aborted) {
    life = new AbortController();
  }
};

const living = (): AbortSignal => life.signal;

export { end, living, renew };

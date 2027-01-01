/**
 * Whether a list that asks the instance for what is typed still waits for its answer: nothing was read yet, or
 * what it shows was found for other words. Reading again what is already shown, by itself, is not waiting.
 */
export const isAsking = (query: { isLoading: boolean; isFetching: boolean; isPlaceholderData: boolean }) =>
  query.isLoading || (query.isFetching && query.isPlaceholderData);

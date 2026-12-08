// `node:zlib` for just-bash in a web page, which has none: gzip and gunzip say so when run.
const missing = () => {
  throw new Error("gzip is not available in a web page");
};
export const gzipSync = missing;
export const gunzipSync = missing;
export const deflateSync = missing;
export const inflateSync = missing;
export const constants = {};
export default { gzipSync, gunzipSync, deflateSync, inflateSync, constants };

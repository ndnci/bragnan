// Metro as Expo sets it up for a workspace, and the recording of the demo when there is one.
const { getDefaultConfig } = require("expo/metro-config");
const recording = require("./recording");

const config = getDefaultConfig(__dirname);
const { resolveRequest } = config.resolver;

config.resolver.resolveRequest = (context, name, platform) => {
  if (name === "demo-recording") {
    return recording.there ? { type: "sourceFile", filePath: recording.path } : { type: "empty" };
  }
  return (resolveRequest ?? context.resolveRequest)(context, name, platform);
};

module.exports = config;

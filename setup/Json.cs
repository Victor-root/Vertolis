using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace Vertolis.Setup;

[JsonSerializable(typeof(JsonNode))]
[JsonSerializable(typeof(SavedPlacement.Saved))]
internal sealed partial class Json : JsonSerializerContext;

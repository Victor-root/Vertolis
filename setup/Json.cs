using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace Vertolis.Setup;

[JsonSerializable(typeof(JsonNode))]
internal sealed partial class Json : JsonSerializerContext;

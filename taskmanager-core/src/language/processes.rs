//! Spanish captions for process actions, rankings and properties.
pub(super) fn spanish(original: &str) -> &str {
    match original {
        "1 row" => "1 fila",
        "Copy path" => "Copiar ruta",
        "Reveal executable" => "Mostrar ejecutable",
        "Path copied." => "Ruta copiada.",
        "Opening file manager…" => "Abriendo el gestor de archivos…",
        "Could not reveal executable" => "No se pudo mostrar el ejecutable",
        "File manager unavailable" => "Gestor de archivos no disponible",
        "Properties" => "Propiedades",
        "Fewer details" => "Menos detalles",
        "User CPU" => "CPU usuario",
        "Kernel CPU" => "CPU núcleo",
        "User time" => "Tiempo de usuario",
        "CPU time" => "Tiempo de CPU",
        "Architecture" => "Arquitectura",
        "Started" => "Inicio",
        "Priority" => "Prioridad",
        "Page faults/sec" => "Fallos de página/s",
        "Most page faults/sec" => "Más fallos de página/s",
        "Faults/sec" => "Fallos/s",
        "Copy-on-write faults" => "Fallos por copia al escribir",
        "Copy-on-write faults/sec" => "Fallos por copia al escribir/s",
        "Major faults/sec" => "Fallos mayores/s",
        "Major faults" => "Fallos mayores",
        "COW faults" => "Fallos COW",
        "Major/s" => "Mayores/s",
        "All faults" => "Todos",
        "Page faults" => "Fallos de página",
        "Private memory" => "Memoria privada",
        "Switches/sec" => "Cambios/s",
        "Context switches" => "Cambios de contexto",
        "Most context switches/sec" => "Más cambios de contexto/s",
        "Bars compare each reading with the highest matching value." => {
            "Las barras comparan cada lectura con el valor más alto del filtro."
        }
        _ => original,
    }
}

//! Spanish captions for memory activity and per-sample counters.
pub(super) fn spanish(original: &str) -> &str {
    match original {
        "Average request size" => "Tamaño medio de E/S",
        "Request size" => "Tamaño de E/S",
        "Interface errors/s" => "Errores de interfaz/s",
        "Pkt/s" => "Paq/s",
        "Mcast" => "Multidif.",
        "Multicast" => "Multidifusión",
        "Multicast packets/s" => "Paquetes de multidifusión/s",
        "Multicast in" => "Multidifusión recibida",
        "Multicast out" => "Multidifusión enviada",
        "Multicast in/s" => "Multidifusión recibida/s",
        "Multicast out/s" => "Multidifusión enviada/s",
        "Multicast packets since the interface counters reset" => {
            "Paquetes de multidifusión desde el reinicio de los contadores de la interfaz"
        }
        "Local drops/s" => "Descartes locales/s",
        "Retries" => "Reintentos",
        "Disk errors/s" => "Errores de disco/s",
        "Disk retries/s" => "Reintentos de disco/s",
        "Read errors/s" => "Errores de lectura/s",
        "Write errors/s" => "Errores de escritura/s",
        "Read retries/s" => "Reintentos de lectura/s",
        "Write retries/s" => "Reintentos de escritura/s",
        "Errors" => "Errores",
        "Drops" => "Descartes",
        "Errors/s" => "Errores/s",
        "Drops/s" => "Descartes/s",
        "Receive errors/s" => "Errores al recibir/s",
        "Send errors/s" => "Errores al enviar/s",
        "Receive drops/s" => "Descartes al recibir/s",
        "Send drops/s" => "Descartes al enviar/s",
        "Packets" => "Paquetes",
        "Packet size" => "Tamaño de paquete",
        "Average packet size" => "Tamaño medio de paquete",
        "Avg packet in" => "Media al recibir",
        "Avg packet out" => "Media al enviar",
        "Average bytes per packet during this sample" => {
            "Promedio de bytes por paquete durante esta muestra"
        }
        "Maximum transmission unit configured for this interface" => {
            "Unidad máxima de transmisión configurada para esta interfaz"
        }
        "Avg queue" => "Cola media",
        "Avg queue depth" => "Cola media",
        "Latency and queue depth" => "Latencia y cola",
        "In flight" => "En curso",
        "Read latency" => "Latencia de lectura",
        "Write latency" => "Latencia de escritura",
        "Read / write latency" => "Latencias de E/S",
        "Latency" => "Latencia",
        "Disk timing" => "Actividad del disco",
        "Read requests" => "Lecturas",
        "Write requests" => "Escrituras",
        "Completed requests since the disk counters reset" => {
            "Solicitudes completadas desde el reinicio de los contadores del disco"
        }
        "Free pages" => "Páginas libres",
        "Speculative" => "Especulativa",
        "Unused RAM, excluding speculative pages" => {
            "RAM sin usar, excluidas las páginas especulativas"
        }
        "Reclaimable data read ahead from disk" => {
            "Datos leídos por anticipado del disco que se pueden descartar"
        }
        "Memory cache" => "Memoria caché",
        "Purgeable" => "Purgable",
        "File-backed and purgeable memory combined" => {
            "Suma de la memoria de archivos y la purgable"
        }
        "Part of the cache that apps allow the system to discard" => {
            "Parte de la caché que las aplicaciones permiten al sistema descartar"
        }
        "Page lists" => "Listas de páginas",
        "Inactive" => "Inactiva",
        "RAM on the active list, recently accessed" => "RAM en la lista activa, de acceso reciente",
        "RAM on the inactive list, still resident" => "RAM en la lista inactiva, aún residente",
        "Tagged pages" => "Páginas etiquetadas",
        "Resident" => "Residente",
        "Tagged pages currently in RAM" => "Páginas etiquetadas en RAM",
        "Original size of tagged pages in the compressor" => {
            "Tamaño original de las páginas etiquetadas en el compresor"
        }
        "Active and inactive by type" => "Activas e inactivas por tipo",
        "Anonymous pages on the active and inactive lists" => {
            "Páginas anónimas en las listas activa e inactiva"
        }
        "File-backed pages on the active and inactive lists" => {
            "Páginas de archivos en las listas activa e inactiva"
        }
        "Page backing" => "Respaldo de páginas",
        "Anonymous" => "Anónimas",
        "File-backed" => "De archivos",
        "Anonymous pages in RAM, including purgeable memory" => {
            "Páginas anónimas en RAM, incluida la memoria purgable"
        }
        "Pages in RAM backed by files" => "Páginas en RAM respaldadas por archivos",
        "Commit charge" => "Memoria confirmada",
        "Commit limit" => "Límite de compromiso",
        "Highest commit charge since system startup" => {
            "Máximo de memoria confirmada desde el inicio del sistema"
        }
        "Peak commit" => "Máximo confirmado",
        "Virtual memory committed by the system" => "Memoria virtual confirmada por el sistema",
        "Current system limit, which may change or be exceeded" => {
            "Límite actual del sistema, que puede cambiar o superarse"
        }
        "Page creation" => "Creación de páginas",
        "Events/sample" => "Eventos/muestra",
        "Zero fill" => "A cero",
        "Pages filled with zeros since the previous sample" => {
            "Páginas inicializadas a cero desde la muestra anterior"
        }
        "Zero-filled pages and copy-on-write faults since the previous sample" => {
            "Páginas inicializadas a cero y fallos de copia al escribir desde la muestra anterior"
        }
        "Page reuse" => "Reutilización de páginas",
        "Reactivated" => "Reactivadas",
        "Purged" => "Purgadas",
        "Inactive pages returned to active use since the previous sample" => {
            "Páginas inactivas reactivadas desde la muestra anterior"
        }
        "Purgeable pages discarded since the previous sample" => {
            "Páginas purgables descartadas desde la muestra anterior"
        }
        "Swap available" => "Intercambio disponible",
        "Swap" => "Intercambio",
        "Page I/O" => "E/S de páginas",
        "Major" => "Mayores",
        "COW" => "COW",
        "Faults/sample" => "Fallos/muestra",
        "Page faults since the previous sample" => "Fallos de página desde la muestra anterior",
        "Copy-on-write faults since the previous sample" => {
            "Fallos de copia al escribir desde la muestra anterior"
        }
        "Major faults since the previous sample" => "Fallos mayores desde la muestra anterior",
        "Pages/sample" => "Páginas/muestra",
        "Compression" => "Compresión",
        "Compress" => "Comprimir",
        "Expand" => "Expandir",
        "Pages since the previous sample" => "Páginas desde la muestra anterior",
        "Page ins" => "Páginas leídas",
        "Page outs" => "Páginas escritas",
        _ => super::processes::spanish(original),
    }
}

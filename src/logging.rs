//! Log su stderr senza decorazioni: i messaggi informativi escono come testo
//! semplice, gli altri livelli con un prefisso ("Avviso:", "Errore:", "[debug]").

use std::fmt;

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::{
    fmt::{format::Writer, FmtContext, FormatEvent, FormatFields},
    registry::LookupSpan,
};

struct Plain;

impl<S, N> FormatEvent<S, N> for Plain
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        match *event.metadata().level() {
            Level::ERROR => write!(writer, "Errore: ")?,
            Level::WARN => write!(writer, "Avviso: ")?,
            Level::DEBUG | Level::TRACE => write!(writer, "[debug] ")?,
            Level::INFO => {}
        }
        ctx.field_format().format_fields(writer.by_ref(), event)?;
        writeln!(writer)
    }
}

/// Livello massimo da `-v` (ripetibile) e `-q` (ripetibile).
pub fn level(verbose: u8, quiet: u8) -> Level {
    match (verbose as i16) - (quiet as i16) {
        i16::MIN..=-2 => Level::ERROR,
        -1 => Level::WARN,
        0 => Level::INFO,
        1 => Level::DEBUG,
        _ => Level::TRACE,
    }
}

/// Installa il sottoscrittore globale (da chiamare una sola volta, all'avvio).
pub fn init(verbose: u8, quiet: u8) {
    let _ = tracing_subscriber::fmt()
        .with_max_level(level(verbose, quiet))
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .event_format(Plain)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbosity_levels() {
        assert_eq!(level(0, 0), Level::INFO);
        assert_eq!(level(1, 0), Level::DEBUG);
        assert_eq!(level(2, 0), Level::TRACE);
        assert_eq!(level(0, 1), Level::WARN);
        assert_eq!(level(0, 2), Level::ERROR);
        assert_eq!(level(1, 1), Level::INFO);
    }
}

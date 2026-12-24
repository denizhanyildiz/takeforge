"""Shared console output (rich). log() prints pipeline steps; warn()/ok() print status."""

from rich.console import Console

console = Console()


def log(msg):
    console.print(f"[bold cyan]▶[/] {msg}")


def ok(msg):
    console.print(f"[bold green]✔[/] {msg}")


def warn(msg):
    console.print(f"[yellow]•[/] {msg}")


def info(msg):
    console.print(f"  {msg}")

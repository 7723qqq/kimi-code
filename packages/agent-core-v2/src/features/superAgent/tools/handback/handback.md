Hand the whole ticket back because the request is outside the mandate you were given. The ticket id is bound to this session.

Use it ONLY when the whole ticket should be closed as dropped because the work itself is out of scope — calling `SuperAgentHandback` closes the entire ticket as `dropped` without emitting a `ready` report. If part of the request is inside the mandate and part is outside, finish the in-scope work and report it with `SuperAgentReport` (`ready`), explicitly listing the out-of-scope remainder in your report so it can be routed separately; do not call `SuperAgentHandback` on a ticket that has deliverable in-scope work you want accepted.

Handing back ends the ticket and tells the thread why. Do not use it to avoid a hard task, and do not use it when a concrete question would unblock you; that is `SuperAgentReport` with state `blocked`.

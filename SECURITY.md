# Security

Report a vulnerability through GitHub's private vulnerability reporting on this repository, and not in a
public issue.

Two kinds matter most here:

- **A gate that passes what it should refuse**: an unproved port reported as proved, a proof about another
  executable than the one that ran, or an edited recording that is accepted.
- **Code that runs when it should not.** `record`, `replay`, `diff` and `gate` run the original and the port with your
  rights, by design, so use them on code that you trust. `analyze` only reads, and `status` and
  `explain-error` run nothing of a unit's.

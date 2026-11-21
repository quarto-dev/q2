---
title: Knitr to PDF
---

# Output

::: {#fig-line}

::: {.cell}

```{.r .cell-code}
plot(1:10)
```

::: {.cell-output-display}

![](knitr-pdf_files/figure-pdf/fig-line-1.pdf){#fig-line fig-pos="H"}

:::

:::

A line figure ZZFIGCAP

:::

::: {.cell}

```{.r .cell-code}
knitr::kable(data.frame(alpha = 1:2, beta = c("ZZCELLA", "ZZCELLB")))
```

::: {.cell-output-display}

| alpha | beta    |
| ----: | :------ |
| 1     | ZZCELLA |
| 2     | ZZCELLB |

:::

:::

::: {#tbl-x}

::: {#tbl-x .cell}

```{.r .cell-code}
knitr::kable(data.frame(gamma = 1:2, delta = c("p", "q")))
```

::: {.cell-output-display}

| gamma | delta |
| ----: | :---- |
| 1     | p     |
| 2     | q     |

:::

:::

A labeled table ZZTBLCAP

:::

See @tbl-x and @fig-line.

````{.r .cell-code}
cat("```{=latex}\n\\begin{center}ZZRAWLATEX\\end{center}\n```\n")
````

```{=latex}
\begin{center}ZZRAWLATEX\end{center}
```

::: {.cell}

```{.r .cell-code}
for (i in 1:3) plot(1:i)
```

::: {.cell-output .cell-output-display}

```{=tex}
\animategraphics[,controls,loop]{1}{knitr-pdf_files/figure-pdf/unnamed-chunk-3-}{1}{3}
```

:::

:::

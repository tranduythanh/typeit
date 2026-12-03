# Mathematics in typeit

Vietnamese: Tiếng Việt. Inline $\alpha_i^2+\beta_i^2$ and \(\det A\).
A forward reference to equation \eqref{eq:matrix}, then \ref{eq:align}.

$$
\begin{equation}\label{eq:matrix}
A = \begin{pmatrix}
\dfrac{1}{1+x^2} & \sum_{k=1}^{n} k^2 & \int_0^1 t^2\,dt \\
\begin{matrix} a & b \\ c & d \end{matrix} & \sqrt{1+\dfrac{1}{y}} & \cdots \\
0 & \mathbf{I}_n & \prod_{j=1}^{m} (1+x_j)
\end{pmatrix}
\end{equation}
$$

\begin{align}
f(x) &= x^2 + 2x + 1 \label{eq:align} \\
     &= (x+1)^2 \notag
\end{align}

\begin{align*}
g(t) &= \begin{cases} t^2, & t\geq 0 \\ -t, & t<0 \end{cases} \\
B &= \left[\begin{array}{cc|c} 1 & 0 & a \\ 0 & 1 & b \end{array}\right]
\end{align*}

\[
\newcommand{\vect}[1]{\boldsymbol{#1}}
\vect{v} = \begin{bmatrix}v_1 \\ v_2 \\ \vdots \\ v_n\end{bmatrix},
\qquad \qty(\frac{1}{1+x}),\quad \mathbb{R},\quad \mathcal{F}
\]

The backward reference is \eqref{eq:matrix}.

| Feature | Result |
| --- | --- |
| Matrix | nested rows |
| References | forward and backward |

```tex
\label{code:literal} $$not math$$
```

`$not_inline_math$` stays literal. Cost: \$5 and \$10.

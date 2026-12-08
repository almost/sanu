function Post({ letter }) {
  return (
    <article>
      <h2>{letter.subject}</h2>
      <p>{letter.body}</p>
    </article>
  );
}

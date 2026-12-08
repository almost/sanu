function Post({ letter }) {
  return (
    <Envelope open={letter.read}>
      {letter.body && (
        <article>
          <h2>{letter.subject}</h2>
          <p>{letter.body}</p>
        </article>
      )}
    </Envelope>
  );
}
